// Text of the preview as Pango markup. Safe words have full brightness, the rest is darker, and each word that appears gets
// brighter from zero. No imports, thus Node.js can test it.

const OPEN = 0.6;
const FADE = 240;
/** The words of one update start within this time. */
const SPREAD = 700;
const STEP = 140;
const DOT = 400;
/** The preview shows the end of a long text. */
const MOST = 60;
/** So many old words can be gone before a word that stays. */
const REACH = 5;

const split = text => text.match(/\S+/g) ?? [];

/** The part that counts for a comparison: "Tag," and "tag" are equal. */
const essence = word => word.toLowerCase().match(/[\p{L}\p{N}](.*[\p{L}\p{N}])?/u)?.[0] ?? word;

const escape = text => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

/** Finds each word of the new text in the old one, from left to right: its number there, or undefined for a new word. */
export function keptWords(before, after) {
    const old = before.map(essence);
    let next = 0;
    return after.map(word => {
        const place = old.indexOf(essence(word), next);
        if (place === -1 || place > next + REACH)
            return undefined;
        next = place + 1;
        return place;
    });
}

export class LiveWords {
    constructor(animated = true) {
        this._animated = animated;
        this._words = [];
        this._births = [];
        this._settled = 0;
    }

    get text() {
        return this._words.join(' ');
    }

    /** `now` in milliseconds. */
    update(settled, open, now) {
        const words = split(settled + open);
        const kept = keptWords(this._words.slice(-MOST * 2), words.slice(-MOST * 2));
        const [oldOffset, newOffset] = [this._words, words].map(list => Math.max(0, list.length - MOST * 2));
        const fresh = kept.filter(index => index === undefined).length;
        const step = Math.min(STEP, SPREAD / Math.max(1, fresh));
        let count = 0;
        this._births = words.map((_, i) => {
            const old = kept[i - newOffset];
            if (i < newOffset || !this._animated)
                return -Infinity;
            return old === undefined ? now + step * count++ : this._births[old + oldOffset];
        });
        this._words = words;
        // A word at the border belongs to the open part.
        this._settled = open === '' || /^\s/.test(open) || /\s$/.test(settled)
            ? split(settled).length : Math.max(0, split(settled).length - 1);
    }

    /** Pango markup at this time. `listening`: three dots say that more text can come. */
    markup(now, listening) {
        const from = Math.max(0, this._words.length - MOST);
        const parts = this._words.slice(from).map((word, i) => {
            const full = from + i < this._settled ? 1 : OPEN;
            const age = Math.min(1, Math.max(0, (now - this._births[from + i]) / FADE));
            return span(word, full * age);
        });
        if (from > 0)
            parts.unshift(span('…', OPEN));
        if (listening) {
            const bright = this._animated ? Math.floor(now / DOT) % 3 : 1;
            parts.push([0, 1, 2].map(i => span('.', i === bright ? 0.9 : 0.35)).join(''));
        }
        return parts.join(' ');
    }
}

// Pango reads 0 as "not set".
const span = (text, alpha) => alpha >= 1
    ? escape(text) : `<span alpha="${Math.max(1, Math.round(alpha * 100))}%">${escape(text)}</span>`;
