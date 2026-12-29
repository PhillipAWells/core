import { assertCount } from '../internal/assert-count.js';

/**
 * A line produced by {@link LineSplitter}.
 */
export interface ISplitLine {
	/** The line text without its terminator; at most `maxLineLength` UTF-16 code units. */
	text: string;

	/** `true` when the line exceeded `maxLineLength` and the excess was discarded. */
	truncated: boolean;
}

/**
 * Options for {@link LineSplitter}.
 */
export interface ILineSplitterOptions {
	/**
	 * Maximum UTF-16 code units retained per line; longer lines are truncated (the excess is
	 * dropped) and flagged. `0` truncates every non-empty line to `''`; `Infinity` means no limit.
	 * @default 8192
	 */
	maxLineLength?: number;
}

/**
 * Incremental line splitter for chunked text streams (child-process output, sockets).
 * Recognizes `\n`, `\r\n` and bare `\r` terminators, including a `\r\n` pair split across chunks.
 * Empty lines are emitted as `{ text: '', truncated: false }`. Input is consumed per code point,
 * so surrogate pairs are never split. Pure string logic with no Node.js dependency.
 *
 * @example
 * ```typescript
 * const splitter = new LineSplitter({ maxLineLength: 1024 });
 * splitter.Push('hel');          // []
 * splitter.Push('lo\nworld');    // [{ text: 'hello', truncated: false }]
 * splitter.Flush();              // { text: 'world', truncated: false }
 * ```
 */
export class LineSplitter {
	private readonly maxLineLength: number;
	private buffer = '';
	private truncated = false;
	private skipLineFeed = false;
	/** The first half of a surrogate pair that ended a chunk. */
	private held = '';

	/**
	 * @param options - Splitter options; see {@link ILineSplitterOptions}
	 * @throws {Error} If `maxLineLength` is not a non-negative integer or `Infinity`
	 */
	constructor(options: ILineSplitterOptions = {}) {
		this.maxLineLength = options.maxLineLength ?? 8192;
		assertCount(this.maxLineLength, 'LineSplitter maxLineLength');
	}

	/**
	 * Feeds a chunk and returns every line completed by it.
	 *
	 * @param chunk - The next piece of text; may start or end mid-line
	 * @returns Completed lines in order (possibly empty)
	 */
	public Push(chunk: string): ISplitLine[] {
		let text = this.held + chunk;
		this.held = '';
		const last = text.charCodeAt(text.length - 1);
		if (last >= 0xd800 && last <= 0xdbff) {
			this.held = text.slice(-1);
			text = text.slice(0, -1);
		}
		return this.consume(text);
	}

	private consume(text: string): ISplitLine[] {
		const lines: ISplitLine[] = [];
		for (const char of text) {
			if (this.skipLineFeed) {
				this.skipLineFeed = false;
				if (char === '\n') continue;
			}
			if (char === '\n' || char === '\r') {
				lines.push({ text: this.buffer, truncated: this.truncated });
				this.buffer = '';
				this.truncated = false;
				this.skipLineFeed = char === '\r';
			} else if (this.truncated || this.buffer.length + char.length > this.maxLineLength) {
				// Once truncated, everything up to the line end is dropped.
				this.truncated = true;
			} else {
				this.buffer += char;
			}
		}
		return lines;
	}

	/**
	 * Returns the final unterminated line, if any, and clears all buffered state (including a
	 * pending `\r` line-feed skip). A trailing terminator leaves nothing pending, so no empty
	 * final line is returned.
	 *
	 * @returns The pending line, or `undefined` when nothing is buffered
	 */
	public Flush(): ISplitLine | undefined {
		// A half pair on its own ends no line
		this.consume(this.held);
		this.held = '';
		const pending = this.buffer.length > 0 || this.truncated ? { text: this.buffer, truncated: this.truncated } : undefined;
		this.buffer = '';
		this.truncated = false;
		this.skipLineFeed = false;
		return pending;
	}
}
