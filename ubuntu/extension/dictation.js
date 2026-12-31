// What the shortcut, Esc, the buttons and the core do, step by step. Everything that belongs to GNOME comes from outside,
// thus Node.js can test it.
//
//   idle ── shortcut ──► recording ── shortcut, stop ──► finishing ── final text ──► idle
//                            └──────────── Esc, X ───────────┴──────────────────────► idle

export class Dictation {
    /**
     * @param {object} parts
     * @param {any} parts.target find() → {ok, reason?, program?, ...}, same(target), insert(target, text)
     * @param {any} parts.core start(id), stop(), cancel()
     * @param {any} parts.view starting(), listening(), level(value), words(settled, open), finishing(), keep(text),
     *     message(text), hide()
     * @param {any} parts.escape grab(), release()
     * @param {Function} parts.modelProblem called if somebody wants to speak, but the model is not ready
     */
    constructor({target, core, view, escape, modelProblem}) {
        this._target = target;
        this._core = core;
        this._view = view;
        this._escape = escape;
        this._modelProblem = modelProblem;
        this._state = 'idle';
        this._id = 0;
        this._field = null;
        this._ready = false;
    }

    get state() {
        return this._state;
    }

    setReady(ready) {
        this._ready = ready;
        if (!ready && this._state !== 'idle')
            this._end();
    }

    toggle() {
        if (this._state === 'recording') {
            this.stop();
        } else if (this._state === 'idle') {
            this._start();
        }
    }

    stop() {
        if (this._state !== 'recording')
            return;
        this._state = 'finishing';
        this._core.stop();
        this._view.finishing();
    }

    _start() {
        if (!this._ready) {
            this._modelProblem();
            return;
        }
        const field = this._target.find();
        if (!field.ok) {
            const program = field.program ? ` (${field.program})` : '';
            this._view.message(field.reason === 'password'
                ? 'No dictation into a password field' : `No text field has the focus${program}`);
            return;
        }
        this._field = field;
        this._state = 'recording';
        this._escape.grab();
        this._view.starting();
        this._core.start(++this._id);
    }

    cancel() {
        if (this._state === 'idle')
            return;
        this._core.cancel();
        this._end();
        this._view.hide();
    }

    _end() {
        this._state = 'idle';
        this._field = null;
        this._escape.release();
    }

    /** A message of the core about a recording. */
    receive(event) {
        // The core can still send something about a dropped recording.
        if (this._state === 'idle' || event.id !== this._id)
            return;
        switch (event.event) {
        case 'recording':
            if (this._state === 'recording')
                this._view.listening();
            break;
        case 'level':
            this._view.level(event.value);
            break;
        case 'partial':
            this._view.words(event.settled, event.open);
            break;
        case 'final':
            this._finish(event.text);
            break;
        case 'error':
            this._fail(event.message);
            break;
        }
    }

    _finish(text) {
        const field = this._field;
        this._end();
        if (text === '') {
            this._view.message('No speech recognized');
        } else if (this._target.same(field)) {
            this._view.hide();
            // The space separates it from the next dictation.
            this._target.insert(field, `${text} `);
        } else {
            this._view.keep(text);
        }
    }

    _fail(message) {
        this._end();
        this._view.message(`Dictation failed: ${message}`);
    }

    /** The core stopped. */
    lost(message) {
        this._ready = false;
        if (this._state !== 'idle')
            this._fail(message);
    }
}
