import Adw from 'gi://Adw';
import Gtk from 'gi://Gtk';

import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

export default class FluesterpostPreferences extends ExtensionPreferences {
    async fillPreferencesWindow(window) {
        const settings = this.getSettings();
        const page = new Adw.PreferencesPage();
        window.add(page);

        const shortcuts = new Adw.PreferencesGroup({
            title: 'Shortcut',
            description: 'Starts and stops the dictation, e.g. <Control><Alt>s'.replace(/</g, '&lt;').replace(/>/g, '&gt;'),
        });
        const shortcut = new Adw.EntryRow({
            title: 'Keys', show_apply_button: true, text: settings.get_strv('toggle-dictation')[0] ?? '',
        });
        shortcut.connect('apply', () => {
            const [valid, key] = Gtk.accelerator_parse(shortcut.text);
            if (valid && key !== 0) {
                shortcut.remove_css_class('error');
                settings.set_strv('toggle-dictation', [shortcut.text]);
            } else {
                shortcut.add_css_class('error');
            }
        });
        shortcuts.add(shortcut);
        page.add(shortcuts);

        const programs = new Adw.PreferencesGroup({
            title: 'Programs that do not report their text fields',
            description: 'Names as the message "No text field has the focus" shows them, with commas between them. ' +
                'The text is pasted there with Ctrl+V.',
        });
        const names = new Adw.EntryRow({
            title: 'Names', show_apply_button: true, text: settings.get_strv('accepted-programs').join(', '),
        });
        names.connect('apply', () => {
            settings.set_strv('accepted-programs', names.text.split(',').map(name => name.trim()).filter(name => name !== ''));
        });
        programs.add(names);
        page.add(programs);
    }
}
