# Spec: <subsystem>

Status: draft | in review | approved (date, reviewer)
Owner approval: pending | <date>

## Purpose
One paragraph: what this subsystem guarantees and why it exists.

## Scope
What this spec covers, and what it explicitly does not.

## Definitions
Terms used below, each in one line.

## State and formats
Every persisted or transmitted structure, with exact byte layouts, encodings, versions and limits.

## Rules
Numbered, testable rules. Each rule names the test, vector or model case that proves it.

R1. <rule> (proved by: <test name / vector file / model case>)

## Failure handling
What happens on crash, corruption, timeout, malformed input and resource exhaustion. Corruption always stops the node.

## Security argument
Why the rules keep the invariants in the root CLAUDE.md, under the stated assumptions. List those assumptions explicitly.

## Test plan
A table mapping each rule to its tests. Include fault injection and cross-platform cases where relevant.

## Open questions
Each in one line, with who decides.

## Changelog
Dated one-line entries.
