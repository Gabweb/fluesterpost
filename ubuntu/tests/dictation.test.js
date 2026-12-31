import assert from 'node:assert/strict';
import {beforeEach, test} from 'node:test';
import {Dictation} from '../extension/dictation.js';

let log, field, dictation;

const record = (name, methods) => Object.fromEntries(methods.map(method =>
    [method, (...args) => log.push([name, method, ...args].join(' ').trim())]));

beforeEach(() => {
    log = [];
    field = {ok: true, window: 'terminal'};
    dictation = new Dictation({
        target: {
            find: () => ({...field}),
            same: before => field.ok && field.window === before.window,
            insert: (_, text) => log.push(`insert [${text}]`),
        },
        core: record('core', ['start', 'stop', 'cancel']),
        view: record('view', ['starting', 'listening', 'level', 'words', 'finishing', 'keep', 'message', 'hide']),
        escape: record('escape', ['grab', 'release']),
        modelProblem: () => log.push('model problem'),
    });
    dictation.setReady(true);
});

const take = () => log.splice(0);

test('press, speak, press: the text goes to the field', () => {
    dictation.toggle();
    assert.deepEqual(take(), ['escape grab', 'view starting', 'core start 1']);
    dictation.receive({event: 'recording', id: 1});
    dictation.receive({event: 'partial', id: 1, settled: 'Hallo', open: ' Welt'});
    dictation.toggle();
    assert.deepEqual(take(), ['view listening', 'view words Hallo  Welt', 'core stop', 'view finishing']);
    dictation.toggle();
    assert.deepEqual(take(), []);
    dictation.receive({event: 'final', id: 1, text: 'Hallo Welt.'});
    assert.deepEqual(take(), ['escape release', 'view hide', 'insert [Hallo Welt. ]']);
});

test('the stop button only ends a recording', () => {
    dictation.stop();
    assert.deepEqual(take(), []);
    dictation.toggle();
    take();
    dictation.stop();
    dictation.stop();
    assert.deepEqual(take(), ['core stop', 'view finishing']);
});

test('without a text field, or in a password field, the microphone stays off', () => {
    field = {ok: false, reason: 'none', program: 'code'};
    dictation.toggle();
    field = {ok: false, reason: 'password'};
    dictation.toggle();
    assert.deepEqual(take(), ['view message No text field has the focus (code)', 'view message No dictation into a password field']);
});

test('without the model it helps and does not record', () => {
    dictation.setReady(false);
    dictation.toggle();
    assert.deepEqual(take(), ['model problem']);
});

test('another focus at the end keeps the text', () => {
    dictation.toggle();
    dictation.toggle();
    field = {ok: true, window: 'browser'};
    take();
    dictation.receive({event: 'final', id: 1, text: 'geheim'});
    assert.deepEqual(take(), ['escape release', 'view keep geheim']);
});

test('Esc drops it, also after the second press, and late messages do nothing', () => {
    dictation.toggle();
    dictation.toggle();
    take();
    dictation.cancel();
    assert.deepEqual(take(), ['core cancel', 'escape release', 'view hide']);
    dictation.receive({event: 'final', id: 1, text: 'zu spät'});
    dictation.toggle();
    take();
    dictation.receive({event: 'final', id: 1, text: 'zu spät'});
    assert.deepEqual(take(), []);
    assert.equal(dictation.state, 'recording');
});

test('no speech, an error and the end of the core release Esc', () => {
    dictation.toggle();
    dictation.receive({event: 'final', id: 1, text: ''});
    dictation.toggle();
    dictation.receive({event: 'error', id: 2, message: 'no microphone'});
    dictation.toggle();
    dictation.lost('the speech core stopped');
    assert.deepEqual(take().filter(line => /release|message/.test(line)), [
        'escape release', 'view message No speech recognized',
        'escape release', 'view message Dictation failed: no microphone',
        'escape release', 'view message Dictation failed: the speech core stopped',
    ]);
});
