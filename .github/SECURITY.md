# Reporting a security problem

Please do not describe it in a public issue. Use **Report a vulnerability** on the
[security page](https://github.com/omakasekim/Dragonfly/security) of this repository. Only the maintainer can read what you
write there, and the answer comes in the same place.

The worst bug Dragonfly can have is a wrong number that looks right. Worth a report above all:

- a shock that is accepted although the notice or the list it cites does not say what it claims;
- a number in a brief or report that does not come from the stored inputs, or that `dragonfly replay` confirms although it
  is wrong;
- text from a web page or a file that makes an agent or Dragonfly do something;
- a page, a file or an agent that reaches files or addresses that it should not.

What helps: the folder of the run, the output of `dragonfly doctor`, and what you expected. The fix comes with a new release,
and the changelog says what it was and which results should be computed again.

[docs/SECURITY.md](../docs/SECURITY.md) says what Dragonfly protects, how, and what it does not.
