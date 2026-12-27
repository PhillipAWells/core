import { describe, expect, it } from 'vitest';
import * as library from '../src/index.js';

describe('package entry point', () => {
	it('exposes exactly the recorded runtime exports', () => {
		expect(Object.keys(library).sort()).toMatchSnapshot();
	});

	it('re-exports every area', () => {
		expect(library.ArrayChunk).toBeTypeOf('function');
		expect(library.EnumKeys).toBeTypeOf('function');
		expect(library.BaseError).toBeTypeOf('function');
		expect(library.Debounce).toBeTypeOf('function');
		expect(library.ObjectClone).toBeTypeOf('function');
		expect(library.CamelCase).toBeTypeOf('function');
		expect(library.Stopwatch).toBeTypeOf('function');
	});
});
