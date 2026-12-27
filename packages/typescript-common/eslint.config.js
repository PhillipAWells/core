import js from '@eslint/js';
import prettier from 'eslint-config-prettier';
import tseslint from 'typescript-eslint';

export default tseslint.config(
	{ ignores: ['dist', 'coverage'] },
	js.configs.recommended,
	tseslint.configs.recommended,
	{
		rules: {
			'@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_', varsIgnorePattern: '^_' }],
		},
	},
	{
		// These public function types accept any signature.
		files: ['src/function/types.ts'],
		rules: { '@typescript-eslint/no-explicit-any': 'off' },
	},
	{
		// Some supported engines lack Object.hasOwn.
		files: ['src/**/*.ts'],
		rules: {
			'no-restricted-properties': ['error', { object: 'Object', property: 'hasOwn', message: 'Use Object.prototype.hasOwnProperty.call.' }],
		},
	},
	prettier,
);
