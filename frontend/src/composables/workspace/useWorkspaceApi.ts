// Compatibility shim: the workspaces API lives in `src/api/workspaces.ts` (E2).
// Existing imports keep working; new code should import from there.
export * from '../../api/workspaces'
