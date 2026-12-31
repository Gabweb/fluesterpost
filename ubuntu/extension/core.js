// Starts the speech core and talks to it: one line of JSON for each message.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const INSTALLED = '/usr/lib/fluesterpost/fluesterpost-core';

export class Core {
    /**
     * @param {string} folder folder of the extension; a core in it goes before the installed one
     * @param {Function} receive gets each message
     * @param {Function} lost gets a text when the core stopped by itself
     */
    constructor(folder, receive, lost) {
        const own = GLib.build_filenamev([folder, 'fluesterpost-core']);
        this._program = GLib.file_test(own, GLib.FileTest.IS_EXECUTABLE) ? own : INSTALLED;
        this._receive = receive;
        this._lost = lost;
        this._process = null;
    }

    get running() {
        return this._process !== null;
    }

    launch() {
        const process = Gio.Subprocess.new([this._program],
            Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE);
        this._process = process;
        this._cancellable = new Gio.Cancellable();
        this._input = process.get_stdin_pipe();
        this._read(process, new Gio.DataInputStream({base_stream: process.get_stdout_pipe()}), this._cancellable);
    }

    _read(process, output, cancellable) {
        output.read_line_async(GLib.PRIORITY_DEFAULT, cancellable, (_, result) => {
            let line = null;
            try {
                [line] = output.read_line_finish_utf8(result);
            } catch (error) {
                if (error.matches(Gio.IOErrorEnum, Gio.IOErrorEnum.CANCELLED))
                    return;
                console.warn(`Flüsterpost: ${error.message}`);
            }
            if (process !== this._process)
                return;
            if (line === null) {
                this._process = null;
                process.force_exit();
                this._lost('the speech core stopped');
                return;
            }
            try {
                this._receive(JSON.parse(line));
            } catch (error) {
                console.error(error);
            }
            // The message can have ended the core.
            if (process === this._process)
                this._read(process, output, cancellable);
        });
    }

    _send(message) {
        if (!this._process)
            return;
        try {
            this._input.write_all(new TextEncoder().encode(`${JSON.stringify(message)}\n`), null);
        } catch (error) {
            // The end of the output reports it.
            console.warn(`Flüsterpost: ${error.message}`);
        }
    }

    start(id) {
        this._send({command: 'start', id});
    }

    stop() {
        this._send({command: 'stop'});
    }

    cancel() {
        this._send({command: 'cancel'});
    }

    deleteDownload() {
        this._send({command: 'delete-download'});
    }

    destroy() {
        this._cancellable?.cancel();
        const process = this._process;
        this._process = null;
        process?.force_exit();
    }
}
