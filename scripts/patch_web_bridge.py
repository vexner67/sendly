from pathlib import Path
import sys

def patch_bridge(path):
    source = path.read_text()
    caret = "for (const field of [h.textarea, h.input, h.password]) placeField(field, rect);"
    anchored = """for (const field of [h.textarea, h.input, h.password]) {
        const anchor = field === h.password && h.passwordAnchorRect;
        const bounds = anchor ? [anchor[0] + ox, anchor[1] + oy, anchor[2], anchor[3]] : rect;
        placeField(field, bounds);
    }"""
    label = "    field._a11yOwnerKey = f ? (h.key || '') : '';"
    geometry = """    if (field === h.password) {
        h.passwordAnchorRect = f?.sec && Array.isArray(f.r) ? f.r : null;
        if (h.passwordAnchorRect) {
            const [ox, oy] = caretOrigin(h);
            const [x, y, w, height] = h.passwordAnchorRect;
            placeField(field, [x + ox, y + oy, w, height]);
        }
    }
"""
    if source.count(caret) != 1 or source.count(label) != 1:
        raise RuntimeError("Pinned Rune input bridge changed; review password geometry patch")
    replacements = [
        (
            "    form.setAttribute('autocomplete', 'on');\n",
            "    form.setAttribute('autocomplete', 'off');\n",
            "Rune hidden input form autocomplete",
        ),
        (
            """    const password = document.createElement('input');
    password.type = 'password';
    password.setAttribute('aria-label', DEFAULT_PASSWORD_INPUT_LABEL);
    password.autocomplete = 'current-password';
    password.setAttribute('autocomplete', 'current-password');
""",
            """    const password = document.createElement('input');
    // Sendly password fields hold file passphrases, not account credentials. Keeping the hidden
    // proxy as a plain text input stops iCloud Keychain and browser password managers from
    // offering AutoFill when a password field receives focus.
    password.type = 'text';
    password.setAttribute('aria-label', DEFAULT_PASSWORD_INPUT_LABEL);
    password.autocomplete = 'off';
    password.setAttribute('autocomplete', 'off');
""",
            "Rune hidden password proxy creation",
        ),
        (
            """    if (secure) {
        if (field.inputMode !== mode) field.inputMode = mode;
        const nextAf = af || 'current-password';
        if (field.autocomplete !== nextAf) field.autocomplete = nextAf;
        setAttrIfChanged(field, 'autocomplete', nextAf);
        const nextName = af === 'new-password' ? 'new-password' : 'password';
        if (field.name !== nextName) field.name = nextName;
        setAttrIfChanged(field, 'autocorrect', 'off');
""",
            """    if (secure) {
        if (field.inputMode !== mode) field.inputMode = mode;
        if (field.tagName === 'INPUT') {
            if (field.type !== 'text') field.type = 'text';
            if (field.autocomplete !== 'off') field.autocomplete = 'off';
            setAttrIfChanged(field, 'autocomplete', 'off');
            if (field.name !== '') field.name = '';
            removeAttrIfPresent(field, 'name');
        }
        setAttrIfChanged(field, 'autocorrect', 'off');
""",
            "Rune secure input semantics",
        ),
        (
            """                if (h.peerSecure) {
                    const pAf = peerAutofill || 'current-password';
                    if (f.autocomplete !== pAf) f.autocomplete = pAf;
                    setAttrIfChanged(f, 'autocomplete', pAf);
                    const pName = pAf === 'new-password' ? 'new-password' : 'password';
                    if (f.name !== pName) f.name = pName;
                    setAttrIfChanged(f, 'name', pName);
                } else {
""",
            """                if (h.peerSecure) {
                    if (f.tagName === 'INPUT' && f.type !== 'text') f.type = 'text';
                    if (f.autocomplete !== 'off') f.autocomplete = 'off';
                    setAttrIfChanged(f, 'autocomplete', 'off');
                    if (f.name !== '') f.name = '';
                    removeAttrIfPresent(f, 'name');
                } else {
""",
            "Rune peer password autofill",
        ),
    ]
    source = source.replace(caret, anchored).replace(label, geometry + label)
    for old, new, description in replacements:
        if source.count(old) != 1:
            raise RuntimeError(f"Pinned Rune bridge changed; review {description} patch")
        source = source.replace(old, new)
    path.write_text(source)

paths = list(Path(sys.argv[1]).glob("snippets/**/bridge.js"))
if len(paths) != 1:
    raise RuntimeError("Expected one Rune browser bridge")
patch_bridge(paths[0])
