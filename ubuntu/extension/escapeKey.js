// Esc belongs to the dictation while it runs. The program with the focus does not get it.
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class EscapeKey {
    constructor(pressed) {
        this._action = Meta.KeyBindingAction.NONE;
        this._signal = global.display.connect('accelerator-activated', (_, action) => {
            if (this._action !== Meta.KeyBindingAction.NONE && action === this._action)
                pressed();
        });
    }

    grab() {
        if (this._action !== Meta.KeyBindingAction.NONE)
            return;
        this._action = global.display.grab_accelerator('Escape', Meta.KeyBindingFlags.IGNORE_AUTOREPEAT);
        if (this._action === Meta.KeyBindingAction.NONE)
            console.warn('Flüsterpost: Esc is not available');
        else
            Main.wm.allowKeybinding(Meta.external_binding_name_for_action(this._action), Shell.ActionMode.NORMAL);
    }

    release() {
        if (this._action === Meta.KeyBindingAction.NONE)
            return;
        Main.wm.allowKeybinding(Meta.external_binding_name_for_action(this._action), Shell.ActionMode.NONE);
        global.display.ungrab_accelerator(this._action);
        this._action = Meta.KeyBindingAction.NONE;
    }

    destroy() {
        this.release();
        global.display.disconnect(this._signal);
    }
}
