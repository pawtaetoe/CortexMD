import js from '@eslint/js'
import prettier from 'eslint-config-prettier'
import react from 'eslint-plugin-react'
import reactHooks from 'eslint-plugin-react-hooks'
import globals from 'globals'

export default [
  // Agent worktrees under .claude/ hold their own copies and builds.
  {
    ignores: [
      'dist/',
      'dist-webview/',
      'src/webview/codec/',
      'target/',
      'src-tauri/target/',
      '.claude/',
    ],
  },
  js.configs.recommended,
  {
    files: ['**/*.{js,jsx,mjs}'],
    languageOptions: {
      ecmaVersion: 'latest',
      sourceType: 'module',
      globals: { ...globals.browser, ...globals.node },
      parserOptions: { ecmaFeatures: { jsx: true } },
    },
    settings: { react: { version: 'detect' } },
    plugins: { react, 'react-hooks': reactHooks },
    rules: {
      ...react.configs.recommended.rules,
      ...react.configs['jsx-runtime'].rules,
      ...reactHooks.configs.recommended.rules,
      // Plain JavaScript project: props are not typed with PropTypes.
      'react/prop-types': 'off',
    },
  },
  // Formatting belongs to Prettier.
  prettier,
]
