## What this changes

<!-- And why. Link any related issue. -->

## How it was verified

<!-- Commands you ran and what you observed. Add screenshots for UI changes. -->

## Checklist

- [ ] Tests cover the new behaviour
- [ ] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [ ] For dashboard changes: `pnpm format:check lint typecheck test build` pass
- [ ] API changes: `apps/dashboard/openapi.json` and the generated types are regenerated
- [ ] Database changes are a **new** migration; existing ones are untouched
- [ ] UI uses shadcn/ui components as documented
- [ ] Security impact considered (new input, new endpoint, new permission)
- [ ] README updated where behaviour changed
