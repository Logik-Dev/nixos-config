Propose ONE Conventional Commits message: `type(scope): subject`, subject in the
imperative without a trailing period.

The body explains the **why** — the constraint, the pitfall settled, what a
reviewer will not guess by reading the diff. What the change does is already in
the diff, do not restate it.

If the diff mixes several intentions, say so and propose splitting it into
several commits rather than one catch-all message.

Do not commit, do not change anything: return the message only.
