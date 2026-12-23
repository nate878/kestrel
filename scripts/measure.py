#!/usr/bin/env python3
"""M1 PR 10: the real-process measurement, by hand on one Linux machine, without root.

  cargo build -p kestrel-cli --release --locked --features devnet,measure
  scripts/measure.py OUT --nodes 7 --load loaded [--window 120] [--sync]

Every validator is one real `kestrel-measure` process (the shipped node's own path) in its own
network namespace: 50 Mbit/s up, and the simulation's home latencies one way (20-40 ms within a
region, 45-60 ms across; no jitter, no loss). Many nodes on one drive would measure the drive, so
at most node 0 uses it (`--drive`); the others keep their files in RAM and, with `--sync-times`
(an earlier `--drive` run's OUT/sync-times), each of their syncs lasts as long as one of its
kind did on that drive. The load's transfers are timed from their sending to each node's commit. Real
wallets (`kestrel send`) pay beside the load, from an account whose keys are stored and from new
accounts' first sends.

It writes OUT (which must not exist): each node's blocks, metrics and samples, `summary.json`,
and node 0's files (test keys; delete OUT when done). HOME is inside OUT: the real ~/.kestrel is
never read. Everything else lives in private namespaces that end with the run.
"""

import argparse
import json
import os
import random
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target" / "release"
WORDS = "abandon " * 23 + "art"
TICKS = os.sysconf("SC_CLK_TCK")
MARSHAL_FETCH = "engine_engine_resolver_resolver_"
# Each partition's owner, by the start of its name: the first match counts.
SOURCES = (("voter-", "vote journal"), ("marshal-cache", "marshal: blocks and certificates by view"),
           ("marshal-application", "marshal: progress"), ("marshal-", "marshal: finalized archives"),
           ("store-wal", "store: WAL"), ("store-boundary", "store: commit point"),
           ("store-state", "store: state"), ("store-history", "store: history"),
           ("store-archive", "store: receipts"))


def sh(*args, **kw):
    return subprocess.run([str(a) for a in args], check=True, text=True, capture_output=True, **kw).stdout


def rows(path):
    """The fields of each whole line: a running process may be writing the last one."""
    return [l.split() for l in path.read_text().rpartition("\n")[0].splitlines()]


def quantile(xs, q):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(q * len(xs)))] if xs else None


# ---- the network -------------------------------------------------------------------------

def delay_ms(seed, a, b):
    """One way, a to b: `sim/src/network.rs`'s `Home` ranges."""
    r = random.Random(f"{seed}/{a}/{b}")
    return r.randint(20, 40) if a % 2 == b % 2 else r.randint(45, 60)


def network(n, seed, mbit):
    """Namespaces h0..h(n-1) for the nodes and h(n) for the clients, on one bridge."""
    sh("mount", "-t", "tmpfs", "tmpfs", "/run")
    os.makedirs("/run/netns")
    sh("ip", "link", "add", "br0", "type", "bridge")
    sh("ip", "link", "set", "br0", "up")
    for i in range(n + 1):
        ns = f"h{i}"
        sh("ip", "netns", "add", ns)
        sh("ip", "link", "add", f"v{i}", "type", "veth", "peer", "name", "eth0", "netns", ns)
        sh("ip", "link", "set", f"v{i}", "master", "br0", "up")
        rate = f"{mbit}mbit" if i < n else "10gbit"
        tc = [f"qdisc add dev eth0 root handle 1: htb default 999",
              f"class add dev eth0 parent 1: classid 1:1 htb rate {rate} ceil {rate} quantum 1514",
              f"class add dev eth0 parent 1:1 classid 1:999 htb rate 1mbit ceil {rate} quantum 1514"]
        for j in range(n + 1):
            if j == i:
                continue
            tc += [f"class add dev eth0 parent 1:1 classid 1:{j + 10} htb rate 1mbit ceil {rate} quantum 1514",
                   f"qdisc add dev eth0 parent 1:{j + 10} netem delay {delay_ms(seed, i, j)}ms limit 20000",
                   f"filter add dev eth0 parent 1: protocol ip u32 match ip dst 10.9.0.{j + 1}/32 flowid 1:{j + 10}"]
        sh("ip", "netns", "exec", ns, "ip", "-batch", "-",
           input=f"link set lo up\naddr add 10.9.0.{i + 1}/24 dev eth0\nlink set eth0 up\n")
        sh("ip", "netns", "exec", ns, "tc", "-batch", "-", input="\n".join(tc) + "\n")


def carried(n):
    """Bytes each namespace has sent, by destination, as its shaper counted them (IP, TCP and
    Ethernet headers included)."""
    out = []
    for i in range(n):
        classes = json.loads(sh("ip", "netns", "exec", f"h{i}", "tc", "-s", "-j", "class", "show", "dev", "eth0"))
        sent = {}
        for c in classes:
            minor = int(c["handle"].split(":")[1], 16) if "handle" in c else 0
            for j in range(n + 1):
                if minor == int(str(j + 10), 16):
                    sent[j] = c["stats"]["bytes"] if "stats" in c else c.get("bytes", 0)
        out.append(sent)
    return out


# ---- the processes -----------------------------------------------------------------------

class Run:
    def __init__(self, a, out):
        self.a, self.out, self.n = a, out, a.nodes
        self.nodes, self.others, self.samples = [None] * a.nodes, [], []
        self.done, self.sends, self.lock = threading.Event(), [], threading.Lock()
        self.events = {}

    def exec(self, ns, args, log, env=None):
        with open(self.out / log, "ab") as f:
            return subprocess.Popen(["ip", "netns", "exec", f"h{ns}", *map(str, args)], stdout=f,
                                    stderr=subprocess.STDOUT, env={**os.environ, **(env or {})})

    def prepare(self):
        ram = self.out / "ram"
        ram.mkdir()
        sh("mount", "-t", "tmpfs", "-o", f"size={self.a.ram}g,mode=700", "tmpfs", ram)
        self.dir = ram / "devnet"
        hosts = [x for i in range(self.n) for x in ("--host", f"10.9.0.{i + 1}:30000")]
        sh(BIN / "kestrel", "devnet", "init", self.dir, "--validators", self.n, *hosts)
        if self.a.drive:
            drive = self.out / "drive-node-0"
            shutil.copytree(self.dir / "node-0", drive)
            sh("mount", "--bind", drive, self.dir / "node-0")
        sh("gcc", "-O2", "-shared", "-fPIC", "-o", ram / "shim.so", ROOT / "scripts/measure/syncshim.c", "-ldl")
        self.ram = ram

    def start(self, i, sync=False):
        env = {"LD_PRELOAD": str(self.ram / "shim.so")}
        if self.a.sync_times and i < self.a.slow:
            env["SYNC_TIMES"] = str(Path(self.a.sync_times).resolve())
            env["SYNC_PLAN"] = self.a.plan
            env["SYNC_START"] = str(random.Random(f"{self.a.seed}/{i}").randrange(1000))
        env["SYNC_TRACE"] = str(self.out / f"node-{i}.syncs")
        args = [BIN / "kestrel-measure", "node", self.dir, i, self.out] + (["--sync"] if sync else [])
        # One node that uses no drive lists every transaction, for the payment times.
        args += ["--txs"] if i == 1 else []
        self.nodes[i] = self.exec(i, args, f"node-{i}.log", env)

    def proc(self, i, name):
        try:
            return Path(f"/proc/{self.nodes[i].pid}/{name}").read_text()
        except OSError:
            return None

    def cpu(self, i):
        """Seconds of CPU the node has used, and each of its threads."""
        threads = {}
        try:
            for t in os.listdir(f"/proc/{self.nodes[i].pid}/task"):
                stat = Path(f"/proc/{self.nodes[i].pid}/task/{t}/stat").read_text()
                f = stat.rsplit(")", 1)[1].split()
                threads[t] = (int(f[11]) + int(f[12])) / TICKS
        except OSError:
            pass
        stat = self.proc(i, "stat")
        f = stat.rsplit(")", 1)[1].split() if stat else ["0"] * 20
        return (int(f[11]) + int(f[12])) / TICKS, threads

    def sample(self):
        """Once a second: each node's CPU, resident memory, peak memory, descriptors, and the
        bytes that left its namespace; and the whole machine's idle time."""
        while not self.done.wait(1):
            dev = {l.split(":")[0].strip(): l.split(":")[1].split() for l in
                   Path("/proc/net/dev").read_text().splitlines()[2:]}
            row = {"t": time.time(), "nodes": []}
            f = Path("/proc/stat").read_text().splitlines()[0].split()[1:]
            row["idle"], row["total"] = int(f[3]) + int(f[4]), sum(map(int, f))
            for i in range(self.n):
                status = self.proc(i, "status") or ""
                kb = {k: int(v) for k, v in re.findall(r"^(VmRSS|VmHWM):\s+(\d+) kB", status, re.M)}
                try:
                    fds = len(os.listdir(f"/proc/{self.nodes[i].pid}/fd"))
                except OSError:
                    fds = None
                row["nodes"].append({"cpu": self.cpu(i)[0], "rss": kb.get("VmRSS"), "hwm": kb.get("VmHWM"),
                                     "fds": fds, "sent": int(dev[f"v{i}"][0])})
            self.samples.append(row)

    # ---- the wallets: one process a command, as a person runs it ----

    def wallet(self, home, words, client):
        (home / ".kestrel").mkdir(parents=True, mode=0o700)
        (home / ".kestrel" / "devnet").write_text(f"{self.dir}\n{client}\n")
        self.kestrel(home, ["wallet", "restore"], f"{words}\nn\n")

    def kestrel(self, home, args, answers=""):
        r = subprocess.run(["ip", "netns", "exec", f"h{self.n}", str(BIN / "kestrel"), *args], input=answers,
                           text=True, capture_output=True, env={**os.environ, "HOME": str(home)})
        return r

    def pay(self, kind, home, args, answers=""):
        at = time.time()
        r = self.kestrel(home, [*args, "--json"], answers)
        whole = time.time() - at
        m = re.search(r'"seconds":([0-9.]+)', r.stdout)
        ok = r.returncode == 0 and '"finalized":true' in r.stdout and m
        with self.lock:
            self.sends.append({"t": at, "kind": kind, "seconds": float(m[1]) if ok else None, "whole": whole,
                               "error": None if ok else (r.stdout + r.stderr)[-300:]})

    def wallets(self):
        homes = self.ram / "homes"
        a = homes / "a"
        self.wallet(a, WORDS, 1)
        to = json.loads(self.kestrel(a, ["receive", "--json"]).stdout.splitlines()[-1])["address"]

        def known():
            while not self.done.is_set():
                self.pay("known", a, ["send", "0.01", to], "y\n")

        def new():
            k = 0
            while not self.done.is_set():
                k += 1
                home = homes / f"new-{k}"
                self.wallet(home, sh(BIN / "kestrel-measure", "phrase", k).strip(), 2)
                self.pay("faucet", home, ["faucet", "1"])
                self.pay("first", home, ["send", "0.01", to], "y\n")

        self.threads = [threading.Thread(target=t, daemon=True) for t in (known, new)]
        for t in self.threads:
            t.start()

    # ---- the run ----

    def height(self, i):
        try:
            return int(rows(self.out / f"node-{i}.commits")[-1][0])
        except (OSError, IndexError):
            return 0

    def wait(self, what, limit, ready):
        until = time.time() + limit
        while not ready():
            for i, p in enumerate(self.nodes):
                if p.poll() is not None:
                    sys.exit(f"node {i} stopped: {(self.out / f'node-{i}.log').read_text()[-500:]}")
            if time.time() > until:
                sys.exit(f"{what}: not within {limit} s")
            time.sleep(0.2)

    def run(self):
        for i in range(self.n):
            self.start(i)
        self.wait("every node commits", 60, lambda: all(self.height(i) > 5 for i in range(self.n)))
        if self.a.load != "idle":
            extra = ["--first-sends"] if self.a.load == "first-sends" else []
            self.others.append(self.exec(self.n, [BIN / "kestrel", "devnet", "load", self.dir, *extra,
                                                  "--times", self.out / "sent"], "load.log"))
        self.wallets()
        time.sleep(self.a.warm)
        threading.Thread(target=self.sample, daemon=True).start()
        self.mark("open")
        time.sleep(self.a.window)
        self.mark("close")
        # Node 1 writes its blocks in order: one timed after the window means it has written all of
        # the window's. Then every other node must have them too.
        opened, closed = self.events["open"]["t"], self.events["close"]["t"]
        log = self.out / "node-1.commits"
        self.wait("node 1 commits a block after the window", 120,
                  lambda: int(rows(log)[-1][2]) > closed * 1000)
        self.blocks = window_blocks({int(h): int(c) for h, _, c in rows(log)}, opened, closed)
        self.wait("every node commits the window's blocks", 120,
                  lambda: all(self.height(i) >= self.blocks[-1] for i in range(self.n)))
        self.check_load()
        if self.a.sync:
            self.sync_one()
            self.check_load()
        self.done.set()

    def check_load(self):
        for p in self.others:
            if p.poll() is not None:
                sys.exit(f"the load stopped: {(self.out / 'load.log').read_text()[-500:]}")

    def mark(self, name):
        self.events[name] = {"t": time.time(), "carried": carried(self.n),
                             "threads": [self.cpu(i) for i in range(self.n)],
                             "io": [self.proc(i, "io") for i in range(self.n)]}

    def sync_one(self):
        """The last node is killed and loses its stores and marshal's data, keeping its signer
        record and vote journal, then starts by syncing (decision 0053, D-5). The data lost here
        is in this run's own RAM disk."""
        i = self.n - 1
        self.nodes[i].kill()
        self.nodes[i].wait()
        data = self.dir / f"node-{i}"
        lost = [d for d in data.iterdir() if d.name.startswith(("store-", "marshal-"))]
        away = self.ram / "lost"
        away.mkdir()
        for d in lost:
            d.rename(away / d.name)
        time.sleep(2)
        before = max(self.height(j) for j in range(i))
        at = time.time()
        log = self.out / f"node-{i}.log"
        self.start(i, sync=True)
        self.wait("the lost node syncs", 600, lambda: "synced to" in log.read_text())
        height, ms = re.search(r"synced to (\d+) in (\d+) ms", log.read_text()).groups()
        synced = time.time()

        def caught():
            return any(int(b) > synced * 1000 for _, b, _ in rows(self.out / f"node-{i}.commits"))

        self.wait("the synced node commits a new block", 120, caught)
        time.sleep(15)
        self.events["sync"] = {"at": at, "tip_before": before, "synced_to": int(height), "sync_ms": int(ms),
                               "first_new_commit_s": round(self.first_after(i, synced) - at, 2)}

    def first_after(self, i, t):
        for _, built, committed in rows(self.out / f"node-{i}.commits"):
            if int(built) > t * 1000:
                return int(committed) / 1000
        return float("nan")


# ---- the figures -------------------------------------------------------------------------

def prom(path):
    """A metrics file: name and labels to value."""
    out = {}
    for line in path.read_text().splitlines():
        if line and not line.startswith("#"):
            name, value = line.rsplit(" ", 1)
            out[name] = float(value)
    return out


class Figures:
    """Metrics over the window: each node's first file after it opened and last before it closed."""

    def __init__(self, out, i, opened, closed):
        files = sorted((int(p.stem.split("-")[2]), p) for p in out.glob(f"node-{i}-*.prom"))
        inside = [(t, p) for t, p in files if opened * 1000 <= t <= closed * 1000]
        if len(inside) < 2:
            sys.exit("the window is too short: it needs two metrics files, 10 s apart")
        (t0, a), (t1, b) = inside[0], inside[-1]
        self.seconds, self.a, self.b = (t1 - t0) / 1000, prom(a), prom(b)

    def delta(self, prefix):
        return {k: v - self.a.get(k, 0) for k, v in self.b.items() if k.startswith(prefix)}

    def sum(self, prefix):
        return sum(self.delta(prefix).values())

    def histogram(self, name):
        buckets = {}
        for k, v in self.delta(name + "_bucket").items():
            le = re.search(r'le="([^"]+)"', k)[1]
            buckets[float("inf") if le == "+Inf" else float(le)] = v
        return {"sum": self.sum(name + "_sum"), "count": self.sum(name + "_count"), "buckets": buckets}


def merged(hs):
    out = {"sum": 0, "count": 0, "buckets": {}}
    for h in hs:
        out["sum"] += h["sum"]
        out["count"] += h["count"]
        for le, v in h["buckets"].items():
            out["buckets"][le] = out["buckets"].get(le, 0) + v
    return out


def hist_quantile(h, q):
    """In ms, interpolated inside its bucket."""
    want, low, below = q * h["count"], 0.0, 0.0
    for le in sorted(h["buckets"]):
        if h["buckets"][le] >= want and h["count"]:
            if le == float("inf"):
                return round(low * 1000)
            inside = h["buckets"][le] - below
            return round(1000 * (low + (le - low) * ((want - below) / inside if inside else 1)))
        low, below = le, h["buckets"][le]
    return None


def window_blocks(times, opened, closed):
    """The heights between the last block node 1 timed before the window and the first after it:
    what every figure of the load covers. One it has no time for stays in, for `complete`."""
    before = max((h for h, at in times.items() if at < opened * 1000), default=None)
    after = min((h for h, at in times.items() if at > closed * 1000), default=None)
    if before is None or after is None or after <= before + 1:
        sys.exit("node 1 timed no block before the window, inside it or after it: no figures")
    return range(before + 1, after)


def complete(committed, blocks):
    """Ends the run unless every node timed every one of `blocks`."""
    for i, c in enumerate(committed):
        missing = [h for h in blocks if h not in c]
        if missing:
            sys.exit(f"node {i} has no commit time for {len(missing)} blocks from {missing[0]}: no figures")


def summarise(run, out):
    n, opened, closed = run.n, run.events["open"], run.events["close"]
    window = closed["t"] - opened["t"]
    samples = [r for r in run.samples if opened["t"] <= r["t"] <= closed["t"]]
    figures = [Figures(out, i, opened["t"], closed["t"]) for i in range(n)]
    nodes, lags, committed = [], [], []
    for i in range(n):
        blocks = [tuple(map(int, r)) for r in rows(out / f"node-{i}.commits")]
        committed.append({h: c for h, _, c in blocks})
        mine = [b for b in blocks if opened["t"] * 1000 <= b[1] <= (closed["t"] - 2) * 1000]
        lag = [c - b for _, b, c in mine]
        lags += lag
        s = [r["nodes"][i] for r in samples]
        up = [closed["carried"][i].get(j, 0) - opened["carried"][i].get(j, 0) for j in range(n + 1)]
        second = [(b["sent"] - a["sent"]) * 8 / 1e6 for a, b in zip(s, s[1:])]
        cpu = [(b["cpu"] - a["cpu"]) for a, b in zip(s, s[1:])]
        busiest = max((v - opened["threads"][i][1].get(t, 0) for t, v in closed["threads"][i][1].items()), default=0)
        f = figures[i]
        verify, build = (f.histogram(f"engine_engine_marshaled_{k}_duration") for k in ("verify", "build"))
        rss = [x["rss"] / 1024 for x in s if x["rss"]]
        fifth = max(1, len(rss) // 5)
        nodes.append({
            "node": i, "drive": "real" if i == 0 and run.a.drive else f"RAM{', delayed' if run.a.sync_times and i < run.a.slow else ''}",
            "commit_lag_ms": {"p50": quantile(lag, .5), "p99": quantile(lag, .99)}, "blocks": len(mine),
            "missed_heights": mine[-1][0] - mine[0][0] + 1 - len(mine) if mine else None,
            "cores": round((closed["threads"][i][0] - opened["threads"][i][0]) / window, 3),
            "cores_peak_1s": round(max(cpu), 2), "busiest_thread": round(busiest / window, 3),
            "rss_mib": {"start": round(sum(rss[:fifth]) / fifth), "end": round(sum(rss[-fifth:]) / fifth),
                        "peak": round(max(x["hwm"] for x in s if x["hwm"]) / 1024)},
            "fds_max": max(x["fds"] or 0 for x in s),
            "up_mbps": {"peers": round(sum(up[:n]) * 8 / window / 1e6, 2),
                        "clients": round(up[n] * 8 / window / 1e6, 2), "peak_1s": round(max(second), 1)},
            "verify_ms": round(1000 * verify["sum"] / verify["count"], 1) if verify["count"] else None,
            "build_ms": round(1000 * build["sum"] / build["count"], 1) if build["count"] else None,
            "verify_and_build_share": round((verify["sum"] + build["sum"]) / f.seconds, 3),
            "block_fetches": f.sum(MARSHAL_FETCH + "fetch_total"),
            "block_fetches_since_start": sum(v for k, v in f.b.items() if k.startswith(MARSHAL_FETCH + "fetch_total")),
            "block_requests_sent": f.sum(MARSHAL_FETCH + "fetcher_requests_sent"),
            "timeouts": f.sum("engine_engine_simplex_voter_state_timeouts_total"),
            "nullifications": f.sum("engine_engine_simplex_voter_state_nullifications_total"),
            "shard_failures": f.sum("engine_engine_shards_reconstruction_failures"),
            "transactions_dropped": f.sum("engine_engine_clients_transactions_transactions_dropped"),
        })
    complete(committed, run.blocks)
    planned(out, min(n, run.a.slow), run.a.plan, opened["t"], closed["t"])
    finality = merged(f.histogram("engine_engine_simplex_voter_finalization_latency") for f in figures)
    sends = [s for s in run.sends if opened["t"] <= s["t"] <= closed["t"]]
    pays = {}
    for kind in ("known", "first", "faucet"):
        xs = [s["seconds"] for s in sends if s["kind"] == kind and s["seconds"] is not None]
        failed = [s["error"] for s in sends if s["kind"] == kind and s["seconds"] is None]
        pays[kind] = {"count": len(xs), "failed": len(failed), "p50_s": quantile(xs, .5), "p90_s": quantile(xs, .9),
                      "mean_s": round(sum(xs) / len(xs), 3) if xs else None, "errors": failed[:3],
                      "whole_command_p50_s": round(quantile([s["whole"] for s in sends if s["kind"] == kind], .5) or 0, 2)}
    syncs = drive_times(out) if run.a.drive else []
    blocks, rate = nodes[1]["blocks"], load_committed(run, out) / window
    result = {
        "nodes": n, "load": run.a.load, "window_s": round(window, 1),
        "machine_busy": round(1 - (samples[-1]["idle"] - samples[0]["idle"]) / (samples[-1]["total"] - samples[0]["total"]), 3),
        "finality_at_leader_ms": {"p50": hist_quantile(finality, .5), "p99": hist_quantile(finality, .99),
                                  "mean": round(1000 * finality["sum"] / finality["count"]), "count": finality["count"]},
        "commit_after_block_time_ms": {"p50": quantile(lags, .5), "p99": quantile(lags, .99)},
        "block_interval_ms": round(1000 * (window - 2) / blocks) if blocks else None,
        "load_committed_per_s": None if run.a.load == "idle" else round(rate, 1),
        "payments": pays, "load_payments_ms": load_payments(run, out, opened["t"], closed["t"], committed),
        "drive_sync_us": {"count": len(syncs), "p50": quantile(syncs, .5), "p99": quantile(syncs, .99),
                          "mean": round(sum(syncs) / len(syncs))} if syncs else None,
        "sync": run.events.get("sync"), "per_node": nodes,
        "disk": disk_syncs(out, n, opened["t"], closed["t"], len(run.blocks), load_committed(run, out)),
    }
    if run.a.sync:
        result["sync_serving"] = serving(run, out)
    return result


def drive_times(out):
    """Node 0's durable operations as `sync-times`, for a later run's --sync-times."""
    times = [(int(us), kind) for _, us, kind, *_ in rows(out / "node-0.syncs")]
    (out / "sync-times").write_text("".join(f"{us} {kind}\n" for us, kind in times))
    return [us for us, _ in times]


def planned(out, n, plan, opened, closed):
    """Ends the run unless every item of the plan changed an operation of the window at each of the
    `n` nodes that replay times: as in the shim, the first item that matches counts."""
    items = [item.split("=")[0] for item in plan.split(",") if item]
    for i in range(n if items else 0):
        labels = {" ".join(r[2:]) for r in rows(out / f"node-{i}.syncs") if opened * 1e6 <= int(r[0]) <= closed * 1e6}
        used = {next((item for item in items if l.startswith(item)), None) for l in labels}
        for item in items:
            if item not in used:
                sys.exit(f"--plan: {item!r} changed no operation at node {i}: no figures")


def disk_syncs(out, n, opened, closed, blocks, payments):
    """The durable operations of the window by source and kind (`syncshim.c`): how many a block
    takes at one node, their mean time, and one payment's share of them. An estimate at the window's
    edges: operations count by when they began, payments by their block."""
    found = {}
    for i in range(n):
        for at, us, kind, *partition in rows(out / f"node-{i}.syncs"):
            if opened * 1e6 <= int(at) <= closed * 1e6:
                name = partition[0] if partition else ""
                source = next((s for start, s in SOURCES if name.startswith(start)), "other")
                xs = found.setdefault((source, kind), [0, 0])
                xs[0] += 1
                xs[1] += int(us)
    per = n * max(1, blocks)
    total = sum(k for k, _ in found.values())
    return {"per_block": round(total / per, 2),
            "per_payment": round(total / n / payments, 3) if payments else None,
            "by_source": [{"source": s, "kind": k, "per_block": round(c / per, 2), "mean_ms": round(us / c / 1000, 2)}
                          for (s, k), (c, us) in sorted(found.items())]}


def load_committed(run, out):
    """How many of the load's transfers are in the window's blocks."""
    if run.a.load == "idle":
        return 0
    ours = {tx for tx, _, _ in rows(out / "sent")}
    return sum(1 for tx, h in rows(out / "node-1.txs") if tx in ours and int(h) in run.blocks)


def load_payments(run, out, opened, closed, committed):
    """From the load sending each transfer to every node having committed its block, as the
    simulation's payment figure: sent in the window, until 5 s before its end, and committed in
    one of its blocks."""
    if run.a.load == "idle":
        return None
    heights = {tx: int(h) for tx, h in rows(out / "node-1.txs") if int(h) in run.blocks}
    times, never = {"0": [], "1": []}, 0
    for tx, sent, keys in rows(out / "sent"):
        if not opened * 1000 <= int(sent) <= (closed - 5) * 1000:
            continue
        if tx not in heights:
            never += 1
            continue
        times[keys] += [c[heights[tx]] - int(sent) for c in committed]
    return {"never_committed": never,
            **{name: {"samples": len(xs), "p50": quantile(xs, .5), "p90": quantile(xs, .9), "p99": quantile(xs, .99)}
               for name, xs in (("stored_keys", times["0"]), ("first_sends", times["1"]))}}


def serving(run, out):
    """How long peers took to serve the syncing node (network C3), from their last figures."""
    hs = []
    for i in range(run.n - 1):
        last = max(out.glob(f"node-{i}-*.prom"), key=lambda p: int(p.stem.split("-")[2]))
        f = Figures.__new__(Figures)
        f.a, f.b, f.seconds = {}, prom(last), 0
        hs.append(f.histogram("sync_resolver_serve_duration"))
    h = merged(hs)
    return {"served": h["count"], "mean_ms": round(1000 * h["sum"] / h["count"], 2) if h["count"] else None,
            "p99_ms": hist_quantile(h, .99)}


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("out")
    p.add_argument("--nodes", type=int, default=7)
    p.add_argument("--load", choices=["idle", "loaded", "first-sends"], default="loaded")
    p.add_argument("--window", type=int, default=60, help="seconds measured")
    p.add_argument("--warm", type=int, default=20, help="seconds of load before the window")
    p.add_argument("--mbit", type=int, default=50, help="each node's upload")
    p.add_argument("--sync", action="store_true", help="then lose one node's stores and sync them")
    p.add_argument("--drive", action="store_true", help="node 0 uses this machine's drive, under OUT")
    p.add_argument("--sync-times", help="an earlier run's OUT/sync-times, for the nodes in RAM")
    p.add_argument("--plan", default="", help="what-if for --sync-times, as `kind partition=N,...`: N = 0, "
                   "no wait; N > 1, the longest of N waits (scripts/measure/syncshim.c)")
    p.add_argument("--slow", type=int, default=99, help="only the first SLOW nodes use --sync-times")
    p.add_argument("--seed", type=int, default=0x5C10)
    p.add_argument("--ram", type=int, default=12, help="the RAM disk's limit, GiB")
    a = p.parse_args()
    if a.sync_times and (a.drive or a.slow < 1):
        p.error("--sync-times goes with neither --drive, whose recording would hold both, nor --slow 0")
    if a.plan and not a.sync_times:
        p.error("--plan changes the times of --sync-times: give both")
    # Inside, this is process 1 of its own process namespace, which ends every process with the run.
    if os.environ.get("KESTREL_MEASURE") != "inside" or os.getpid() != 1:
        os.environ["KESTREL_MEASURE"] = "inside"
        os.execvp("unshare", ["unshare", "-Urnm", "--pid", "--fork", "--kill-child", "--mount-proc",
                              sys.executable, *sys.argv])
    out = Path(a.out).resolve()
    out.mkdir(parents=True, mode=0o700)
    (out / "home").mkdir(mode=0o700)
    os.environ["HOME"] = str(out / "home")
    network(a.nodes, a.seed, a.mbit)
    run = Run(a, out)
    run.prepare()
    run.run()
    for i in range(a.nodes):
        if run.nodes[i].poll() is not None:
            sys.exit(f"node {i} stopped: {(out / f'node-{i}.log').read_text()[-500:]}")
    # `open` and `close` figures come from files written every 10 s.
    result = summarise(run, out)
    (out / "samples.json").write_text(json.dumps(run.samples))
    (out / "sends.json").write_text(json.dumps(run.sends))
    (out / "summary.json").write_text(json.dumps(result, indent=1))
    print(json.dumps(result, indent=1))


if __name__ == "__main__":
    main()
