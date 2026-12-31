import assert from 'node:assert/strict';
import {test} from 'node:test';
import {keptWords, LiveWords} from '../extension/words.js';

const visible = markup => markup.replace(/<[^>]*>/g, '');

test('a word stays the same word with other capitals or punctuation', () => {
    assert.deepEqual(keptWords(['Guten', 'Tag.'], ['guten', 'Tag', 'Welt']), [0, 1, undefined]);
    assert.deepEqual(keptWords(['ich', 'kann', 'das'], ['Ich', 'kenne', 'das']), [0, undefined, 2]);
});

test('safe words are bright, the rest is darker, and words appear in turn', () => {
    const words = new LiveWords();
    words.update('Der Zug', ' fährt um', 0);
    assert.equal(visible(words.markup(5000, false)), 'Der Zug fährt um');
    assert.equal(words.markup(5000, false), 'Der Zug <span alpha="60%">fährt</span> <span alpha="60%">um</span>');
    assert.match(words.markup(150, false), /^<span alpha="63%">Der<\/span> <span alpha="4%">Zug/);
    words.update('Der Zug fährt', ' um zehn', 6000);
    assert.equal(words.markup(6000, false), 'Der Zug fährt <span alpha="60%">um</span> <span alpha="1%">zehn</span>');
});

test('a word that is only partly settled is open', () => {
    const words = new LiveWords(false);
    words.update('Hallo Eisen', 'bahn', 0);
    assert.equal(words.markup(0, false), 'Hallo <span alpha="60%">Eisenbahn</span>');
});

test('markup in the speech is text, and dots show that it listens', () => {
    const words = new LiveWords(false);
    words.update('<b>&', '', 0);
    assert.equal(words.markup(0, false), '&lt;b&gt;&amp;');
    assert.equal(visible(words.markup(0, true)), '&lt;b&gt;&amp; ...');
});

test('a long text shows its end, and its old words do not fade in again', () => {
    const words = new LiveWords();
    const text = Array.from({length: 1500}, (_, i) => `w${i}`);
    words.update(text.join(' '), '', 0);
    words.update(`${text.join(' ')} end`, '', 10000);
    const shown = visible(words.markup(10300, false)).split(' ');
    assert.equal(shown.length, 61);
    assert.deepEqual([shown[0], shown.at(-1)], ['…', 'end']);
    assert.ok(words.markup(10000, false).includes(' w1499 '));
});
