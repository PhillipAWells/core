import { describe, it, expect } from 'vitest';

import { Sleep } from '../src/index.js';

// NOTE: Basic Sleep behavior (resolves after the delay, returns a Promise) is already covered by
// function.spec.ts. This file covers the additive `signal` (AbortSignal) parameter only.

describe('Sleep', () => {
	describe('signal', () => {
		it('resolves normally when signal is provided but never aborts', async () => {
			const controller = new AbortController();
			await expect(Sleep(10, controller.signal)).resolves.toBeUndefined();
		});

		it('rejects immediately if signal is already aborted before calling Sleep', async () => {
			const controller = new AbortController();
			controller.abort(new Error('pre-aborted'));

			await expect(Sleep(10_000, controller.signal)).rejects.toThrow('pre-aborted');
		});

		it('rejects early when the signal aborts mid-sleep, without waiting out the full duration', async () => {
			const controller = new AbortController();
			const start = Date.now();

			const sleeping = Sleep(10_000, controller.signal);
			setTimeout(() => controller.abort(new Error('cancelled')), 10);

			await expect(sleeping).rejects.toThrow('cancelled');
			expect(Date.now() - start).toBeLessThan(1000);
		});

		it('rejects with a generic Error when aborted with a non-Error reason', async () => {
			const controller = new AbortController();
			const sleeping = Sleep(10_000, controller.signal);

			// Some environments/callers abort() with no reason, or a non-Error reason.
			controller.abort('non-error reason');

			await expect(sleeping).rejects.toBeInstanceOf(Error);
		});

		it('does not leave a dangling abort listener after a normal resolution', async () => {
			const controller = new AbortController();
			await Sleep(10, controller.signal);

			// Aborting after the sleep already resolved must not throw or affect anything.
			expect(() => controller.abort(new Error('too late'))).not.toThrow();
		});
	});
});
