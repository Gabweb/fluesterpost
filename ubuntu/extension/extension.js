import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Core} from './core.js';
import {Dictation} from './dictation.js';
import {EscapeKey} from './escapeKey.js';
import {ModelHelp} from './modelHelp.js';
import {Preview} from './preview.js';
import {shortcutName} from './shortcut.js';
import {Target} from './target.js';

const SHORTCUT = 'toggle-dictation';

// GNOME disables it when the screen locks: this ends a recording.
export default class Fluesterpost extends Extension {
    enable() {
        const settings = this.getSettings();
        this._preview = new Preview({
            shortcut: () => shortcutName(settings.get_strv(SHORTCUT)[0] ?? ''),
            stop: () => this._dictation.stop(),
            cancel: () => this._dictation.cancel(),
        });
        this._target = new Target(settings);
        this._core = new Core(this.path, event => this._receive(event), message => this._dictation.lost(message));
        this._help = new ModelHelp(() => this._core.deleteDownload());
        this._escape = new EscapeKey(() => this._dictation.cancel());
        this._dictation = new Dictation({
            target: this._target, core: this._core, view: this._preview, escape: this._escape,
            modelProblem: () => this._help.show(),
        });
        this._launch();
        Main.wm.addKeybinding(SHORTCUT, settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT, Shell.ActionMode.NORMAL, () => {
            // It can have stopped, e.g. after an update.
            if (this._core.running || this._launch())
                this._dictation.toggle();
        });
    }

    _launch() {
        try {
            this._core.launch();
            return true;
        } catch (error) {
            console.error(error);
            this._preview.message(`The speech core does not start: ${error.message}`);
            return false;
        }
    }

    _receive(event) {
        if (event.event === 'model') {
            this._help.update(event);
            this._dictation.setReady(event.state === 'ready');
        } else {
            this._dictation.receive(event);
        }
    }

    disable() {
        Main.wm.removeKeybinding(SHORTCUT);
        this._core.destroy();
        this._escape.destroy();
        this._target.destroy();
        this._help.destroy();
        this._preview.destroy();
        this._core = this._escape = this._target = this._help = this._preview = this._dictation = null;
    }
}
