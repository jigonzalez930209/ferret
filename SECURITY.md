# Security policy

Ferret reads, copies and deletes files and runs plugins you enable, so security
reports matter to us.

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's
[private vulnerability reporting](https://github.com/jigonzalez930209/ferret/security/advisories/new)
with a description, the steps to reproduce and the version affected. We aim to reply
within a week.

## Scope

- Data loss or corruption caused by the copy engine or file operations.
- A path or file name that makes Ferret act outside the folder the user chose.
- Plugins: a plugin is a program you install and enable yourself, and it runs with
  your permissions. Ferret never enables plugins on its own.

Only the latest release is supported.
