// Compatibility shim: the API layer moved to `src/api/` (E2).
// `client.ts` holds the fetch boundary and URL/auth-header helpers; `auth.ts`
// holds the login/token endpoints. Existing imports keep working; new code
// should import from those modules directly.
export * from '../../api/client'
export * from '../../api/auth'
