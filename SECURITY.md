# Security policy

## Supported versions

Only the latest release receives fixes.

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's private
[security advisory form](../../security/advisories/new) for this repository
instead. If that form isn't available, open an issue that only asks for a
private way to get in touch, without any details of the problem.

Please include:

- what an attacker could do, and under which conditions;
- steps or a proof of concept to reproduce it;
- the Clichat version, your OS and your `claude --version`.

You can expect a first answer within a week. Once a fix is released, the
advisory is published with credit to you, unless you prefer otherwise.

## Scope

Clichat starts the `claude` CLI on your machine and shows its output; it does
not run a server and sends nothing anywhere itself. Issues in Claude Code
itself should be reported to Anthropic.
