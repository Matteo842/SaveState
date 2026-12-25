# -*- coding: utf-8 -*-
"""
Translation check for SaveState.

Run it from the project folder:

    python tools/i18n_check.py            report what is missing or wrong
    python tools/i18n_check.py --export   also write lang/_missing_<code>.json
    python tools/i18n_check.py --unused   also list the translations no longer used

It reads every tr("...") and trn("...", "...") of the page
(apps/savestate-gui/ui/src) and compares them with the files in the "lang"
folder. It never changes the code or the translation files.

What it reports, per language:
  MISSING      text used in the code, no translation yet (shown in English)
  UNUSED       translation whose English text is no longer in the code
  PLACEHOLDER  translation whose {0} {1} ... do not match the English text
"""
import json
import os
import re
import string
import sys

PROJECT_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LANG_DIR = os.path.join(PROJECT_DIR, "lang")


PAGE_DIR = os.path.join(PROJECT_DIR, "apps", "savestate-gui", "ui", "src")
PAGE_STRING = r"""(?:"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')"""
PAGE_CONCAT = re.compile(rf"\s*{PAGE_STRING}(?:\s*\+\s*{PAGE_STRING})*\s*$")
PAGE_TERNARY = re.compile(rf"[^?]*\?\s*({PAGE_STRING})\s*:\s*({PAGE_STRING})\s*$", re.S)
PAGE_CONST = re.compile(rf"\bconst\s+([A-Z_][A-Z0-9_]*)\s*=\s*({PAGE_STRING})\s*;")
LANGUAGE_NAMES = re.compile(r"LANGUAGE_NAMES[^{]*\{(.*?)\};", re.S)
PAGE_CALL = re.compile(r"(?<![\w.$])(trn?)\(")


def page_string(literal):
    """The value of a JavaScript string literal ("..." or '...')."""
    escapes = {"n": "\n", "t": "\t", "r": "\r", "0": "\0"}
    body = literal[1:-1]
    return re.sub(r"\\(u[0-9a-fA-F]{4}|.)",
                  lambda m: chr(int(m.group(1)[1:], 16)) if len(m.group(1)) == 5
                  else escapes.get(m.group(1), m.group(1)), body)


def page_arguments(source, start):
    """The top-level arguments of the call whose "(" is just before start."""
    args, depth, current, i = [], 0, "", start
    while i < len(source):
        c = source[i]
        if c in "\"'`":
            end = i + 1
            while end < len(source) and source[end] != c:
                end += 2 if source[end] == "\\" else 1
            current += source[i:end + 1]
            i = end + 1
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                return args + [current]
            depth -= 1
        elif c == "," and depth == 0:
            args.append(current)
            current = ""
            i += 1
            continue
        current += c
        i += 1
    return args + [current]


def collect_page_texts():
    """tr()/trn() of the page: {text: "file:line"}, texts with values, problems.

    A text is a string, strings joined with +, a ternary between two strings,
    or a const NAME = "..." of the same file. Tests and i18n.ts are skipped.
    """
    texts, with_args, problems = {}, set(), []
    for folder, _, files in os.walk(PAGE_DIR):
        for name in sorted(files):
            if not name.endswith((".ts", ".tsx")) or ".test." in name or name == "i18n.ts":
                continue
            path = os.path.join(folder, name)
            relative = os.path.relpath(path, PROJECT_DIR).replace("\\", "/")
            with open(path, "r", encoding="utf-8") as f:
                source = f.read()
            consts = {m.group(1): page_string(m.group(2)) for m in PAGE_CONST.finditer(source)}
            for call in PAGE_CALL.finditer(source):
                where = f"{relative}:{source.count(chr(10), 0, call.start()) + 1}"
                args = page_arguments(source, call.end())
                count = 2 if call.group(1) == "trn" else 1
                for arg in args[:count]:
                    arg = arg.strip()
                    if PAGE_CONCAT.match(arg):
                        found = ["".join(page_string(s) for s in re.findall(PAGE_STRING, arg))]
                    elif PAGE_TERNARY.match(arg):
                        found = [page_string(s) for s in PAGE_TERNARY.match(arg).groups()]
                    elif arg in consts:
                        found = [consts[arg]]
                    else:
                        problems.append(f"{where}: the text inside tr() must be written directly, "
                                        f"not built from variables")
                        continue
                    for text in found:
                        texts.setdefault(text, where)
                        if len(args) > count:
                            with_args.add(text)
    return texts, with_args, problems


def placeholders(text):
    """The {0} {name} ... fields of a text, or None when the braces are broken."""
    try:
        return sorted({str(field) for _, field, _, _ in string.Formatter().parse(text) if field is not None})
    except ValueError:
        return None


def languages():
    """The languages of the page, code -> name (LANGUAGE_NAMES in i18n.ts)."""
    with open(os.path.join(PAGE_DIR, "common", "i18n.ts"), "r", encoding="utf-8") as f:
        body = LANGUAGE_NAMES.search(f.read()).group(1)
    return dict(re.findall(r'(\w+): "([^"]+)"', body))


def main():
    export = "--export" in sys.argv
    list_unused = "--unused" in sys.argv
    texts, with_args, problems = collect_page_texts()
    print(f"Texts found in the code: {len(texts)}")
    for problem in problems:
        print("  PROBLEM", problem)

    exit_code = 1 if problems else 0
    for code, name in languages().items():
        if code == "en":
            continue
        path = os.path.join(LANG_DIR, f"{code}.json")
        try:
            with open(path, "r", encoding="utf-8") as f:
                translations = json.load(f)
        except FileNotFoundError:
            translations = {}
        except ValueError as e:
            print(f"\n{name} ({code}): the file is not valid JSON: {e}")
            exit_code = 1
            continue

        missing = [text for text in texts if not translations.get(text)]
        unused = [text for text in translations if text not in texts]
        wrong = []
        for text, translated in translations.items():
            if text in with_args and isinstance(translated, str) and translated:
                if placeholders(translated) != placeholders(text):
                    wrong.append(text)

        print(f"\n{name} ({code}): {len(texts) - len(missing)} of {len(texts)} translated")
        for text in missing:
            print(f"  MISSING      {text!r}   ({texts[text]})")
        if unused:
            print(f"  {len(unused)} no longer used" + ("" if list_unused else " (--unused lists them)"))
        for text in unused if list_unused else []:
            print(f"  UNUSED       {text!r}")
        for text in wrong:
            print(f"  PLACEHOLDER  {text!r} -> {translations[text]!r}")
        if missing or wrong:
            exit_code = 1

        if export and missing:
            out_path = os.path.join(LANG_DIR, f"_missing_{code}.json")
            with open(out_path, "w", encoding="utf-8") as f:
                json.dump({text: "" for text in missing}, f, ensure_ascii=False, indent=2)
            print(f"  -> written {out_path}")

    return exit_code


if __name__ == "__main__":
    sys.exit(main())
