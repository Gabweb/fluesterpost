import assert from 'node:assert/strict';
import {test} from 'node:test';
import {shortcutName} from '../extension/shortcut.js';

test('a shortcut gets the names on the keys', () => {
    assert.equal(shortcutName('<Control><Alt>s'), 'Ctrl+Alt+S');
    assert.equal(shortcutName('<Primary><Super>Page_Up'), 'Ctrl+Super+Page Up');
    assert.equal(shortcutName('F9'), 'F9');
    assert.equal(shortcutName(''), '');
});
