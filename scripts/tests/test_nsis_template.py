"""Padboard's NSIS template (apps/desktop/src-tauri/windows/installer.nsi) is
Tauri's own with a few changes: it must follow the Tauri CLI that builds it,
and keep the changes (an update never offers to delete the app data).

    python3 -m unittest discover -s scripts/tests
"""

import json
import os
import re
import unittest

ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
DESKTOP = os.path.join(ROOT, "apps", "desktop")
TEMPLATE = os.path.join(DESKTOP, "src-tauri", "windows", "installer.nsi")


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


class NsisTemplateTest(unittest.TestCase):
    def setUp(self):
        self.template = read(TEMPLATE)

    def test_based_on_the_tauri_cli_in_use(self):
        lock = json.loads(read(os.path.join(DESKTOP, "package-lock.json")))
        cli = lock["packages"]["node_modules/@tauri-apps/cli"]["version"]
        base = re.search(r"^; Base: tauri-cli (\S+)$", self.template, re.M)
        self.assertIsNotNone(base, "no '; Base: tauri-cli X' line")
        self.assertEqual(
            base.group(1),
            cli,
            "@tauri-apps/cli changed: start again from its installer.nsi and "
            "apply the '; Padboard:' changes (see the template's header)",
        )

    def test_used_by_the_build(self):
        conf = json.loads(read(os.path.join(DESKTOP, "src-tauri", "tauri.conf.json")))
        nsis = conf["bundle"]["windows"]["nsis"]
        self.assertEqual(nsis["template"], "windows/installer.nsi")
        for image in ("headerImage", "sidebarImage"):
            path = os.path.join(DESKTOP, "src-tauri", nsis[image])
            self.assertTrue(read_bytes(path).startswith(b"BM"), path)

    def test_the_previous_version_is_uninstalled_as_an_update(self):
        leave = self.template[self.template.index("Function PageLeaveReinstall") :]
        leave = leave[: leave.index("FunctionEnd")]
        self.assertIn('StrCpy $R1 "$R1 /UPDATE /P"', leave)
        # Tauri's conditional flags are gone.
        self.assertNotIn("${IfThen} $UpdateMode = 1 ${|} StrCpy $R1", leave)
        # Padboard is closed with the user's consent before the passive uninstall.
        self.assertLess(
            leave.index("CheckIfAppIsRunning"), leave.index('StrCpy $R1 "$R1 /UPDATE /P"')
        )

    def test_no_delete_checkbox_in_an_update(self):
        show = self.template[self.template.index("Function un.ConfirmShow") :]
        show = show[: show.index("CreateWindowEx")]
        self.assertIn("${IfThen} $UpdateMode = 1 ${|} Return ${|}", show)
        # The deletion itself stays guarded.
        self.assertRegex(
            self.template,
            r"\$\{If\} \$DeleteAppDataCheckboxState = 1\s*\n\s*\$\{AndIf\} \$UpdateMode <> 1",
        )

    def test_no_new_desktop_shortcut_in_an_update(self):
        t = self.template
        # Interactive: the finish page's box is unticked when Padboard was
        # installed without a desktop shortcut.
        self.assertEqual(
            t.index("!define MUI_PAGE_CUSTOMFUNCTION_SHOW PadboardFinishShow"),
            t.index("!insertmacro MUI_PAGE_FINISH") - len("!define MUI_PAGE_CUSTOMFUNCTION_SHOW PadboardFinishShow\n"),
        )
        show = t[t.index("Function PadboardFinishShow") :]
        show = show[: show.index("FunctionEnd")]
        self.assertIn("$PadboardInstalled = 1", show)
        self.assertIn('${AndIfNot} ${FileExists} "$DESKTOP\\${PRODUCTNAME}.lnk"', show)
        self.assertIn("$mui.FinishPage.ShowReadme ${BM_SETCHECK} ${BST_UNCHECKED}", show)
        # Passive / silent: the same rule.
        section = t[t.index("Create desktop shortcut for silent and passive installers") :]
        section = section[: section.index("Call CreateOrUpdateDesktopShortcut")]
        self.assertIn("${If} $PadboardInstalled <> 1", section)
        self.assertIn('${OrIf} ${FileExists} "$DESKTOP\\${PRODUCTNAME}.lnk"', section)

    def test_no_directory_page_when_installed(self):
        t = self.template
        page = t.index("!insertmacro MUI_PAGE_DIRECTORY")
        # The directory page has our PRE function (declared just before it).
        self.assertEqual(
            t.rindex("!define MUI_PAGE_CUSTOMFUNCTION_PRE", 0, page),
            t.index("!define MUI_PAGE_CUSTOMFUNCTION_PRE PadboardSkipDirectory"),
        )
        self.assertLess(t.index("Var PadboardInstalled"), t.index("Function .onInit"))
        skip = t[t.index("Function PadboardSkipDirectory") :]
        skip = skip[: skip.index("FunctionEnd")]
        # Passive mode still skips it, as Tauri's SkipIfPassive did.
        self.assertIn("$PassiveMode = 1", skip)
        self.assertIn("$PadboardInstalled = 1", skip)
        self.assertIn("Abort", skip)
        # Read at start, before the reinstall page may uninstall: same
        # Uninstall key as PageReinstall, and the folder to restore.
        init = t[t.index("Function .onInit") :]
        init = init[: init.index("FunctionEnd")]
        found = init.index("StrCpy $PadboardInstalled 1")
        for read_key in (
            'ReadRegStr $0 SHCTX "${UNINSTKEY}" ""',
            'ReadRegStr $1 SHCTX "${UNINSTKEY}" "UninstallString"',
            'ReadRegStr $1 SHCTX "${MANUPRODUCTKEY}" ""',
        ):
            self.assertLess(init.index(read_key), found, read_key)
        self.assertLess(init.index("!insertmacro SetContext"), found)
        # The registers used later (PageReinstall, EarlyChecks) are kept.
        self.assertIn("Push $0", init)
        self.assertIn("Pop $0", init)

    def test_virtual_screen_removal(self):
        t = self.template
        show = t[t.index("Function un.ConfirmShow") : t.index("FunctionEnd", t.index("Function un.ConfirmShow"))]
        # Never offered to an update, only when Padboard installed it, checked.
        self.assertLess(show.index("$UpdateMode = 1"), show.index("Call un.VddInstalled"))
        self.assertIn("BM_SETCHECK} ${BST_CHECKED}", show)
        self.assertIn("installed-by-padboard.json", t)
        section = t[t.index("Section Uninstall") :]
        removal = section.index('"--remove-display-driver"')
        # Padboard's own elevated routine, never on an update, before its exe goes.
        self.assertIn('ExecShellWait "runas" "$INSTDIR\\${MAINBINARYNAME}.exe"', section)
        self.assertIn("${AndIf} $UpdateMode <> 1", section[:removal])
        self.assertLess(removal, section.index('Delete "$INSTDIR\\${MAINBINARYNAME}.exe"'))
        self.assertIn("$(padboardRemoveVddFailed)", section)

    def test_game_controller_driver_removal(self):
        t = self.template
        show = function_body(t, "un.ConfirmShow")
        joined = "\n".join(show)
        # Never offered to an update, only when Padboard installed it
        # (never Sunshine's or another program's), checked.
        self.assertLess(joined.index("$UpdateMode = 1"), joined.index("Call un.VigemInstalled"))
        self.assertIn("SendMessage $RemoveVigemCheckbox ${BM_SETCHECK} ${BST_CHECKED} 0", show)
        marker = "\n".join(function_body(t, "un.VigemInstalled"))
        self.assertIn('"$9\\Padboard\\vigem\\installed-by-padboard.json"', marker)
        leave = function_body(t, "un.ConfirmLeave")
        self.assertIn(
            "SendMessage $RemoveVigemCheckbox ${BM_GETCHECK} 0 0 $RemoveVigemCheckboxState", leave
        )
        section = t[t.index("Section Uninstall") :]
        removal = section.index('"--remove-gamepad-driver"')
        guard = section.rindex("${If} $RemoveVigemCheckboxState = 1", 0, removal)
        self.assertIn("${AndIf} $UpdateMode <> 1", section[guard:removal])
        self.assertLess(removal, section.index('Delete "$INSTDIR\\${MAINBINARYNAME}.exe"'))
        self.assertIn("$(padboardRemoveVigemFailed)", section)

    def test_confirm_page_checkboxes_have_the_page_as_parent(self):
        # rc.2 (Windows test plan 28.5): WM_GETFONT wrote the font into $1,
        # the page's window, and the virtual screen's checkbox was created
        # with the font as parent: it never appeared.
        body = function_body(self.template, "un.ConfirmShow")
        created = 0
        page = None  # register holding the page's window
        for line in body:
            if re.match(r'FindWindow \$(\d) "#32770"', line):
                page = re.match(r"FindWindow \$(\d)", line).group(1)
                continue
            if "CreateWindowEx" in line:
                parent = re.search(r", p r(\d),", line)
                self.assertIsNotNone(parent, line)
                self.assertIsNotNone(page, "CreateWindowEx before FindWindow")
                self.assertEqual(parent.group(1), page, line)
                created += 1
            if page is not None:
                written = registers_written(self.template, line)
                self.assertNotIn(page, written, f"${page} (the page) overwritten: {line}")
        self.assertEqual(created, 3)

    def test_french_texts_corrected(self):
        t = self.template
        # Tauri's mistyped strings are no longer used...
        for key in (
            "alreadyInstalled",
            "alreadyInstalledLong",
            "newerVersionInstalled",
            "older",
            "unknown",
            "choowHowToInstall",
            "webview2AbortError",
        ):
            self.assertNotIn(f"$({key})", t, key)
        # ...ours are, each defined once in English and once in French.
        used = set(re.findall(r"\$\((padboard\w+)\)", t))
        # 7 corrected texts, 2 for the virtual screen's removal, 2 for the
        # game controller driver's.
        self.assertEqual(len(used), 11, used)
        for key in used:
            for lang in ("ENGLISH", "FRENCH"):
                self.assertEqual(
                    len(re.findall(rf"^LangString {key} \$\{{LANG_{lang}\}} ", t, re.M)),
                    1,
                    f"{key} {lang}",
                )
        french = "\n".join(re.findall(r"^LangString padboard\w+ \$\{LANG_FRENCH\} .*$", t, re.M))
        for typo in ("Déja", "déja", "continer", "éxécuter"):
            self.assertNotIn(typo, french)
        self.assertIn('padboardOlder ${LANG_FRENCH} "ancienne"', t)
        self.assertIn('padboardUnknown ${LANG_FRENCH} "inconnue"', t)
        # Both languages are built (LANG_FRENCH must exist).
        conf = json.loads(read(os.path.join(DESKTOP, "src-tauri", "tauri.conf.json")))
        self.assertEqual(conf["bundle"]["windows"]["nsis"]["languages"], ["English", "French"])


def function_body(template, name):
    """The lines of an NSIS function, stripped, without comments."""
    start = template.index(f"Function {name}")
    body = template[start : template.index("FunctionEnd", start)].splitlines()[1:]
    return [l.strip() for l in body if l.strip() and not l.strip().startswith(";")]


def registers_written(template, line, seen=None):
    """The numbered registers ($0-$9) an NSIS line may write, following Call."""
    written = set()
    first = re.match(r"(StrCpy|IntOp|Pop|FindWindow|ReadEnvStr|ReadRegStr|ReadRegDWORD|GetDlgItem) \$(\d)\b", line)
    if first:
        written.add(first.group(2))
    # SendMessage hwnd msg wparam lparam [output]
    send = re.match(r"SendMessage\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+\$(\d)\b", line)
    if send:
        written.add(send.group(5))
    if line.startswith("System::Call"):
        written.update(re.findall(r"\.r(\d)\b", line))
    call = re.match(r"Call (\S+)", line)
    if call:
        seen = seen or set()
        if call.group(1) not in seen:
            seen.add(call.group(1))
            for inner in function_body(template, call.group(1)):
                written |= registers_written(template, inner, seen)
    return written


def read_bytes(path):
    with open(path, "rb") as f:
        return f.read(2)


if __name__ == "__main__":
    unittest.main()
