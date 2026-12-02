# Security policy

## Reporting a vulnerability

Please report security problems privately through [GitHub security advisories](https://github.com/XSaitoKung2X/disclaude/security/advisories/new), not in public issues. You will get an answer within a week.

Supported is the latest release.

## Scope

In scope: the local HTTP server and its authentication, the hook and statusline commands, the handling of Claude Code transcripts and settings, the installers and packages.

Out of scope: attacks by other processes or users that can already read or write your home directory, profile or config files. They can read the token and change the configuration, and disclaude does not try to defend against them.

The full model is in [docs/security.md](docs/security.md).
