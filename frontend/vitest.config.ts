import { defineConfig } from 'vitest/config'
import vue from '@vitejs/plugin-vue'
import { fileURLToPath, URL } from 'node:url'

export default defineConfig({
  plugins: [vue()],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      // The app loads officeparser's build for browsers; left alone, Node
      // gets its build for Node, which takes a Buffer instead of the
      // ArrayBuffer the app hands it. The mocks of other tests still apply:
      // they go through the same resolution.
      officeparser: fileURLToPath(
        new URL('./node_modules/officeparser/dist/officeparser.browser.mjs', import.meta.url)
      ),
    },
  },
  test: {
    environment: 'happy-dom',
    // DOMPurify reads elements through the getters of the native DOM
    // prototypes. happy-dom does not implement them the way a browser does, and
    // under it the sanitizer fails open: it keeps `<script>` and `onerror`.
    // The tests that render through it run in jsdom instead.
    environmentMatchGlobs: [
      ['src/test/*arkdown*.test.ts', 'jsdom'],
      ['src/test/*ffice*.test.ts', 'jsdom'],
      ['src/test/File{Viewer,PreviewContent}*.test.ts', 'jsdom'],
      [
        'src/test/{csvPreview,editorPaneBuffers,ipynb,PluginsTab,PreviewWindowApp,useFileEditor*,useFileViewerPresenter}*.test.ts',
        'jsdom',
      ],
    ],
    globals: true,
    include: ['src/**/*.{test,spec}.ts'],
    setupFiles: ['src/test/helpers/i18n-preload.ts'],
    // Coverage is reported, not gated (F6). JSON summary is what the baseline
    // in `docs/zh/internals/test-coverage.md` is recorded from.
    coverage: {
      provider: 'v8',
      reporter: ['text-summary', 'json-summary'],
      reportsDirectory: './coverage',
      include: ['src/**/*.{ts,vue}'],
      exclude: ['src/test/**', 'src/types/generated/**', 'src/**/*.d.ts'],
    },
  },
})
