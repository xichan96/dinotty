/**
 * Architectural guardrails for `frontend/src`.
 *
 * The forbidden rules encode the layering we want to keep:
 *   components  ->  composables | api | stores | types
 *   composables -/-> components
 *   api         -/-> components | composables
 *
 * Tests are exempt from the layering rules: mounting a component from a
 * composable's test is normal. They are still checked for circular and
 * unresolvable imports.
 *
 * Debt baseline
 * -------------
 * Dev already has circular imports and layering edges that predate these
 * rules. They are frozen in `.dependency-cruiser-known-violations.json`, which
 * this config feeds to `knownViolations`. The file is a ratchet: when debt is
 * paid down, regenerate it to shrink the baseline; never regenerate it to
 * accept a new violation. Regenerate with:
 *
 *   pnpm --dir frontend exec depcruise src --output-type baseline \
 *     > frontend/.dependency-cruiser-known-violations.json
 *
 * and review the diff before committing.
 *
 * @type {import('dependency-cruiser').IConfiguration}
 */
const knownViolations = require('./.dependency-cruiser-known-violations.json')

const TEST_PATHS = ['(^|/)__tests__/', '^src/test/', '\\.(test|spec)\\.[jt]s$']

module.exports = {
  forbidden: [
    {
      name: 'no-circular',
      severity: 'error',
      comment: 'Circular imports make load order and tree-shaking unpredictable.',
      from: {},
      to: { circular: true },
    },
    {
      name: 'no-unresolvable',
      severity: 'error',
      comment: 'Every import must resolve; a typo here only fails at runtime.',
      from: {},
      to: { couldNotResolve: true },
    },
    {
      name: 'no-composables-to-components',
      severity: 'error',
      comment:
        'Composables must stay UI-agnostic: components may import composables, not the other way around.',
      from: { path: '^src/composables/', pathNot: TEST_PATHS },
      to: { path: '^src/components/' },
    },
    {
      name: 'no-api-to-ui-or-composables',
      severity: 'error',
      comment:
        'API modules may only depend on types/utilities; UI and composables depend on them, not vice versa.',
      from: { path: '^src/api/', pathNot: TEST_PATHS },
      to: { path: '^src/(components|composables)/' },
    },
  ],
  options: {
    knownViolations,
    doNotFollow: { path: 'node_modules' },
    // Resolve the `@/*` alias the same way Vite and vue-tsc do.
    tsConfig: { fileName: 'tsconfig.json' },
    tsPreCompilationDeps: true,
    enhancedResolveOptions: {
      exportsFields: ['exports'],
      conditionNames: ['import', 'require', 'node', 'default'],
    },
    reporterOptions: {
      dot: { collapsePattern: 'node_modules/[^/]+' },
    },
  },
}