import js from '@eslint/js';

const shell = Object.fromEntries(['global', 'console', 'TextEncoder'].map(name => [name, 'readonly']));

export default [
    js.configs.recommended,
    {languageOptions: {globals: shell}, rules: {'no-unused-vars': ['error', {argsIgnorePattern: '^_'}]}},
];
