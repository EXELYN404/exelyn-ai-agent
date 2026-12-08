# Optional Skills

Official skills maintained by EXELYN404 that are **not activated by default**.

These skills ship with the exelyn-agent repository but are not copied to
`~/.exelyn/skills/` during setup. They are discoverable via the Skills Hub:

```bash
exelyn skills browse               # browse all skills, official shown first
exelyn skills browse --source official  # browse only official optional skills
exelyn skills search <query>       # finds optional skills labeled "official"
exelyn skills install <identifier> # copies to ~/.exelyn/skills/ and activates
```

## Why optional?

Some skills are useful but not broadly needed by every user:

- **Niche integrations** — specific paid services, specialized tools
- **Experimental features** — promising but not yet proven
- **Heavyweight dependencies** — require significant setup (API keys, installs)

By keeping them optional, we keep the default skill set lean while still
providing curated, tested, official skills for users who want them.
