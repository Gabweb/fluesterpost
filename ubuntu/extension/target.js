// The text field with the focus.
//
// GNOME's input method knows if a Wayland program has a text field with the focus, and can put text into it. It is one
// object for all programs, thus the window tells them apart. Another field in the same window is not noticed.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import IBus from 'gi://IBus';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const MODIFIERS = Clutter.ModifierType.CONTROL_MASK | Clutter.ModifierType.MOD1_MASK |
    Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.SUPER_MASK | Clutter.ModifierType.MOD4_MASK;
const PASTE_WAIT = 50;
const PASTE_TRIES = 60;
/** The program reads the clipboard some time after Ctrl+V. */
const RESTORE_WAIT = 700;

export class Target {
    constructor(settings) {
        this._settings = settings;
        this._timers = new Set();
        this._keyboard = null;
    }

    destroy() {
        for (const id of this._timers)
            GLib.source_remove(id);
        this._timers.clear();
        this._keyboard = null;
    }

    find() {
        const window = global.display.focus_window;
        if (!window)
            return {ok: false, reason: 'none'};
        const program = window.get_wm_class() ?? '';
        if (Main.inputMethod.currentFocus) {
            // There is no public way to read the kind of the field.
            const purpose = Main.inputMethod._purpose;
            if (purpose === IBus.InputPurpose.PASSWORD || purpose === IBus.InputPurpose.PIN)
                return {ok: false, reason: 'password'};
            return {ok: true, window, paste: false};
        }
        const accepted = this._settings.get_strv('accepted-programs').map(name => name.trim().toLowerCase());
        if (program && accepted.includes(program.toLowerCase()))
            return {ok: true, window, paste: true};
        return {ok: false, reason: 'none', program};
    }

    same(field) {
        const now = this.find();
        return now.ok && now.window === field.window && now.paste === field.paste;
    }

    insert(field, text) {
        if (field.paste)
            this._paste(field, text);
        else
            Main.inputMethod.commit(text);
    }

    _later(milliseconds, run) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, milliseconds, () => {
            if (run() === GLib.SOURCE_CONTINUE)
                return GLib.SOURCE_CONTINUE;
            this._timers.delete(id);
            return GLib.SOURCE_REMOVE;
        });
        this._timers.add(id);
    }

    _paste(field, text) {
        const clipboard = St.Clipboard.get_default();
        clipboard.get_text(St.ClipboardType.CLIPBOARD, (_, before) => {
            clipboard.set_text(St.ClipboardType.CLIPBOARD, text);
            // With Ctrl+Alt still down from the shortcut it would be another key.
            let tries = 0;
            this._later(PASTE_WAIT, () => {
                const [, , pressed] = global.get_pointer();
                if (pressed & MODIFIERS && ++tries < PASTE_TRIES)
                    return GLib.SOURCE_CONTINUE;
                // If it can not paste, the text stays in the clipboard.
                if (pressed & MODIFIERS || global.display.focus_window !== field.window)
                    return GLib.SOURCE_REMOVE;
                this._pressPaste();
                if (before) {
                    this._later(RESTORE_WAIT, () => {
                        clipboard.set_text(St.ClipboardType.CLIPBOARD, before);
                        return GLib.SOURCE_REMOVE;
                    });
                }
                return GLib.SOURCE_REMOVE;
            });
        });
    }

    _pressPaste() {
        this._keyboard ??= Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const press = (key, state) => this._keyboard.notify_keyval(GLib.get_monotonic_time(), key, state);
        press(Clutter.KEY_Control_L, Clutter.KeyState.PRESSED);
        press(Clutter.KEY_v, Clutter.KeyState.PRESSED);
        press(Clutter.KEY_v, Clutter.KeyState.RELEASED);
        press(Clutter.KEY_Control_L, Clutter.KeyState.RELEASED);
    }
}
