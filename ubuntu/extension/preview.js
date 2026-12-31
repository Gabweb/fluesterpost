// The overlay at the bottom of the screen. It never takes the focus. Only its buttons react to the pointer.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Pango from 'gi://Pango';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {LiveWords} from './words.js';

const FRAME = 40;
const FADE = 120;
const MESSAGE_TIME = 3500;

const now = () => GLib.get_monotonic_time() / 1000;

export class Preview {
    /**
     * @param {object} parts
     * @param {() => string} parts.shortcut the name of the shortcut, or ''
     * @param {() => void} parts.stop the stop button: final text
     * @param {() => void} parts.cancel the X button: drops the recording
     */
    constructor({shortcut, stop, cancel}) {
        this._shortcut = shortcut;
        this._words = new LiveWords();
        this._listening = false;
        this._shown = false;
        this._frames = 0;
        this._closing = 0;

        // As large as the monitor, thus the panel can find its place at the bottom.
        /** @type {any} The shell adds `ease` to each actor. */
        this._area = new St.Widget({layout_manager: new Clutter.BinLayout(), reactive: false, visible: false});
        this._panel = new St.BoxLayout({
            style_class: 'fluesterpost-panel',
            x_expand: true, y_expand: true,
            x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.END,
        });
        // A box asks for its height without a width by default, thus wrapped text gets the height of one line.
        this._panel.request_mode = Clutter.RequestMode.HEIGHT_FOR_WIDTH;
        this._area.add_child(this._panel);

        this._microphone = new St.Widget({
            style_class: 'fluesterpost-microphone',
            layout_manager: new Clutter.BinLayout(),
            y_align: Clutter.ActorAlign.CENTER,
        });
        /** @type {any} */
        this._ring = new St.Widget({style_class: 'fluesterpost-ring', x_expand: true, y_expand: true});
        this._ring.set_pivot_point(0.5, 0.5);
        this._microphone.add_child(this._ring);
        this._microphone.add_child(new St.Icon({
            icon_name: 'audio-input-microphone-symbolic',
            style_class: 'fluesterpost-icon',
            x_expand: true, y_expand: true,
            x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
        }));
        this._panel.add_child(this._microphone);

        // No x_expand here or in the text: the panel would calculate the height for the width of the monitor.
        const column = new St.BoxLayout({vertical: true, y_align: Clutter.ActorAlign.CENTER});
        column.request_mode = Clutter.RequestMode.HEIGHT_FOR_WIDTH;
        this._panel.add_child(column);
        this._status = new St.Label({style_class: 'fluesterpost-status'});
        column.add_child(this._status);
        this._text = new St.Label({style_class: 'fluesterpost-text'});
        this._text.clutter_text.set({
            line_wrap: true, line_wrap_mode: Pango.WrapMode.WORD_CHAR, ellipsize: Pango.EllipsizeMode.NONE,
        });
        column.add_child(this._text);

        this._buttons = new St.BoxLayout({style_class: 'fluesterpost-buttons', visible: false});
        column.add_child(this._buttons);
        this._addButton('Copy', () => {
            St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, this._kept);
            this.message('Copied');
        });
        this._addButton('Close', () => this.hide());

        this._controls = new St.BoxLayout({
            style_class: 'fluesterpost-controls', visible: false, y_align: Clutter.ActorAlign.CENTER,
        });
        this._panel.add_child(this._controls);
        this._stop = this._addControl('media-playback-stop-symbolic', 'Stop and insert the text', stop);
        this._addControl('window-close-symbolic', 'Drop the recording', cancel);

        Main.layoutManager.addTopChrome(this._area);
    }

    _addButton(label, clicked) {
        const button = new St.Button({label, style_class: 'button fluesterpost-button', can_focus: false});
        button.connect('clicked', clicked);
        this._buttons.add_child(button);
    }

    _addControl(icon_name, accessible_name, clicked) {
        const button = new St.Button({
            style_class: 'fluesterpost-control', can_focus: false, accessible_name,
            child: new St.Icon({icon_name, style_class: 'fluesterpost-control-icon'}),
        });
        button.connect('clicked', () => clicked());
        this._controls.add_child(button);
        return button;
    }

    destroy() {
        this._stopFrames();
        this._stopClosing();
        this._setShown(false);
        Main.layoutManager.removeChrome(this._area);
        this._area.destroy();
    }

    // The steps of a dictation, see dictation.js.

    starting() {
        this._words = new LiveWords(St.Settings.get().enable_animations);
        this._open('Microphone starts …', {recording: true});
    }

    listening() {
        const shortcut = this._shortcut();
        this._status.text = `Listening – ${shortcut ? `${shortcut} stops, ` : ''}Esc drops it`;
        this._listening = true;
        this._startFrames();
    }

    level(value) {
        const scale = 0.7 + 0.6 * value;
        this._ring.ease({scale_x: scale, scale_y: scale, duration: 100, mode: Clutter.AnimationMode.EASE_OUT_QUAD});
    }

    words(settled, open) {
        this._words.update(settled, open, now());
        this._draw();
        this._startFrames();
    }

    finishing() {
        this._status.text = 'Final text … – Esc drops it';
        this._stop.visible = false;
    }

    keep(text) {
        this._kept = text;
        this._open('The focus changed, thus the text is not inserted', {text, buttons: true});
    }

    message(text) {
        this._open(text, {});
        this._closing = GLib.timeout_add(GLib.PRIORITY_DEFAULT, MESSAGE_TIME, () => {
            this._closing = 0;
            this.hide();
            return GLib.SOURCE_REMOVE;
        });
    }

    hide() {
        this._stopFrames();
        this._stopClosing();
        this._area.ease({
            opacity: 0, duration: FADE, mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            onComplete: () => this._setShown(false),
        });
    }

    _open(status, {text = '', recording = false, buttons = false}) {
        this._stopFrames();
        this._stopClosing();
        this._status.text = status;
        this._text.text = text;
        this._text.visible = text !== '';
        this._microphone.visible = recording;
        this._controls.visible = recording;
        this._stop.visible = true;
        this._buttons.visible = buttons;
        this._ring.remove_all_transitions();
        this._ring.set_scale(0.7, 0.7);

        const monitor = global.display.focus_window?.get_monitor() ?? Main.layoutManager.primaryIndex;
        const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(monitor);
        this._area.set_position(x, y);
        this._area.set_size(width, height);
        this._area.remove_all_transitions();
        this._area.opacity = 255;
        this._setShown(true);
    }

    _setShown(shown) {
        this._area.visible = shown;
        if (shown === this._shown)
            return;
        this._shown = shown;
        // Else a program in full screen can cover it.
        if (shown)
            Meta.disable_unredirect_for_display(global.display);
        else
            Meta.enable_unredirect_for_display(global.display);
    }

    _draw() {
        this._text.clutter_text.set_markup(this._words.markup(now(), this._listening));
        this._text.visible = true;
    }

    _startFrames() {
        if (this._frames)
            return;
        this._draw();
        this._frames = GLib.timeout_add(GLib.PRIORITY_DEFAULT, FRAME, () => {
            this._draw();
            return GLib.SOURCE_CONTINUE;
        });
    }

    _stopFrames() {
        this._listening = false;
        if (this._frames)
            GLib.source_remove(this._frames);
        this._frames = 0;
    }

    _stopClosing() {
        if (this._closing)
            GLib.source_remove(this._closing);
        this._closing = 0;
    }
}
