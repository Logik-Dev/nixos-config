Classify each problem by severity — blocking, important, minor — and give an
actionable recommendation for each. Cite `path/file.ext:line` when you point to
a specific spot.

Verify rather than assume: if a path, symbol or option can be re-read in the
repository, re-read it before asserting it.

Cover, in this priority order:

- what is wrong: evaluation, compilation or runtime errors, nonexistent options,
  wrong types, missing imports, definition order;
- what the change breaks elsewhere: tests, migrations, compatibility, security,
  data;
- consistency with the existing code: repository conventions, tooling,
  introduced debt;
- over-engineering: complexity that does not pay for itself.

Be concise and specific. Do not restate what you are reviewing. If you find
nothing serious, say so in one line rather than padding.
