// Helps the user to bring the model. The browser downloads it, never this program.
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';

import * as Dialog from 'resource:///org/gnome/shell/ui/dialog.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';
import * as ModalDialog from 'resource:///org/gnome/shell/ui/modalDialog.js';

const TITLE = 'Flüsterpost';

const gigabytes = bytes => `${(bytes / 1e9).toFixed(1)} GB`;

const open = uri => {
    try {
        /** @type {any} */
        const context = global.create_app_launch_context(0, -1);
        Gio.AppInfo.launch_default_for_uri(uri, context);
    } catch (error) {
        Main.notifyError(TITLE, error.message);
    }
};

const total = model => gigabytes(model.files.reduce((sum, file) => sum + file.size, 0));

/** What the user has to know, by the state that the core reports. */
export function describe(model) {
    switch (model?.state) {
    case 'missing':
        return `The speech model is missing (${total(model)}). Download these files from the page of its maker, tab ` +
            `"Files and versions":\n\n${model.files.map(file => `${file.there ? '✓' : '–'}  ${file.name}`).join('\n')}\n\n` +
            `Page: ${model.page}\nMove them to: ${model.folder}\n\n` +
            'This program never uses the network. It finds the files by itself and compares their checksums.';
    case 'incomplete':
        return `${model.message} is not complete yet. Is the download or the copy still running?`;
    case 'other':
        return `${model.message} is damaged, or another version than the one that this program was tested with. ` +
            `Expected SHA-256:\n\n${model.files.find(file => file.name === model.message)?.sha256}\n\nPage: ${model.page}`;
    case 'failed':
        return `The model can not be used: ${model.message}`;
    case 'checking':
    case 'packing':
        return 'The model is prepared for this computer. This takes one or two minutes.';
    default:
        return 'The speech core starts. Try again in a moment.';
    }
}

const ModelDialog = GObject.registerClass(
class ModelDialog extends ModalDialog.ModalDialog {
    _init(model) {
        super._init();
        this.contentLayout.add_child(new Dialog.MessageDialogContent({title: TITLE, description: describe(model)}));
        /** @type {any[]} */
        const buttons = [{label: 'Close', action: () => this.close()}];
        if (['missing', 'incomplete', 'other', 'failed'].includes(model?.state)) {
            // The dialog closes, because nothing else can be used while it is open.
            const leave = uri => () => {
                this.close();
                open(uri);
            };
            buttons.push({label: 'Open Model Folder', action: leave(Gio.File.new_for_path(model.folder).get_uri())});
            buttons.push({label: 'Open Model Page', action: leave(model.page), default: true});
        }
        this.setButtons(buttons);
    }
});

export class ModelHelp {
    /** @param {Function} deleteDownload deletes the files that the user downloaded */
    constructor(deleteDownload) {
        this._deleteDownload = deleteDownload;
        this._model = null;
        this._dialog = null;
        this._asked = false;
    }

    /** The core reports a state. Notifications only if the user waits for the result. */
    update(model) {
        const before = this._model?.state;
        this._model = model;
        const setup = this._asked || ['checking', 'packing'].includes(before);
        if (model.state === 'ready') {
            if (setup)
                this._sayReady(model);
            this._asked = false;
        } else if (setup && ['checking', 'other', 'failed'].includes(model.state)) {
            Main.notify(TITLE, describe(model));
        }
    }

    show() {
        this._asked = true;
        this._dialog?.destroy();
        const dialog = new ModelDialog(this._model);
        this._dialog = dialog;
        dialog.connect('destroy', () => {
            if (this._dialog === dialog)
                this._dialog = null;
        });
        dialog.open();
    }

    _sayReady(model) {
        const downloads = model.files.some(file => file.there);
        const source = MessageTray.getSystemSource();
        const notification = new MessageTray.Notification({
            source, title: TITLE,
            body: downloads ? `Ready. The downloaded files are not necessary any more (${total(model)}).` : 'Ready.',
        });
        if (downloads)
            notification.addAction('Delete Downloaded Files', () => this._deleteDownload());
        source.addNotification(notification);
    }

    destroy() {
        this._dialog?.destroy();
        this._dialog = null;
    }
}
