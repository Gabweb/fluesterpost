// The name of a shortcut for people. No imports, thus Node.js can test it.

const MODIFIERS = {
    control: 'Ctrl', ctrl: 'Ctrl', primary: 'Ctrl', ctl: 'Ctrl', alt: 'Alt', mod1: 'Alt',
    shift: 'Shift', shft: 'Shift', super: 'Super', mod4: 'Super',
};

/** '<Control><Alt>s' → 'Ctrl+Alt+S'; '' stays ''. */
export function shortcutName(accelerator) {
    const modifiers = [...accelerator.matchAll(/<([^>]*)>/g)].map(([, name]) => MODIFIERS[name.toLowerCase()] ?? name);
    const key = accelerator.replace(/<[^>]*>/g, '').replace(/_/g, ' ');
    return key === '' ? '' : [...modifiers, key.length === 1 ? key.toUpperCase() : key].join('+');
}
