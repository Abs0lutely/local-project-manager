"""Read bounded local evidence for distribution and resource references."""

from __future__ import annotations

import os
import re
import shlex
import stat
from dataclasses import dataclass, field
from pathlib import Path

from local_project_manager.catalog import io_path, path_key
from local_project_manager.discovery import is_link_info


SIGNALS = {
    "repacker": r"\b(?:third[ -]party\s+(?:repack\w*|packag\w*|distribut\w*)|(?:independent|third[ -]party)\s+repacker|repacked\s+by)\b|第三方.{0,12}(?:整合|打包|分发)|由.{1,20}(?:整合后|预配置后)发布",
    "ready": r"\b(?:pre[ -]?configured|ready to (?:run|use)|configured and ready|extract.{0,70}(?:start|launch|run|use))\b|预配置|解压.{0,30}(?:运行|启动|即用)",
    "official_portable": r"\bofficial\s+portable\b|官方.{0,12}(?:便携版|绿色版|免安装)",
    "self_deployed": r"\b(?:cloned source|(?:create|configure|set up) your own environment|deploy from source)\b|自行(?:部署|安装依赖|配置环境)|克隆源码.{0,30}(?:部署|安装依赖|配置)",
    "suite": r"\b(?:configured tool suite|pre[ -]?configured (?:tool )?(?:suite|collection)|shared launcher)\b|预配置.{0,16}(?:合集|套件)|总启动器|统一启动器",
    "course": r"(?s)(?:\b(?:course|lessons?)\b.{0,160}\b(?:chapter|exercises?|lessons?)\b|课程.{0,100}(?:章节|练习|作业)|按章节.{0,32}(?:练习|作业))",
    "standalone_tool": r"\b(?:independent|stand[ -]?alone|portable)\s+(?:command[ -]line|cli)\s+(?:distribution|tool|build|package)\b|(?:独立|便携).{0,12}(?:命令行|CLI).{0,12}(?:工具|发行|版本)",
    "independent": r"\b(?:independent(?:ly)? (?:maintained|usable)|can be used independently)\b|可独立使用|独立维护",
}
SIGNALS = {name: re.compile(pattern, re.IGNORECASE) for name, pattern in SIGNALS.items()}
NEGATION = re.compile(r"(?:\bnot\s+(?:(?:an?|the)\s+)?|(?:并非|不是|非)\s*)$", re.IGNORECASE)
REFERENCE_LINE = re.compile(
    r"""^\s*["']?(model(?:_path)?|python(?:_path)?|interpreter|runtime)["']?\s*[=:]\s*(.*?)\s*,?\s*$""",
    re.IGNORECASE,
)
CMAKE_COMMAND = re.compile(r"\s*([a-z_][a-z_0-9]*)\s*\(([^()]*)\)\s*(?:#.*)?", re.IGNORECASE)
CMAKE_LITERAL = re.compile(r"[\w .+/-]+")


def cmake_commands(text):
    """Read the simple literal form, leaving control flow and ambiguous syntax to CMake."""
    if len(text) == 8192 or re.search(r"\[=*\[", text):
        return []
    result = []
    for line in text.splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        match = CMAKE_COMMAND.fullmatch(line)
        if not match:
            return []
        name, arguments = match.groups()
        name = name.casefold()
        if name in {"if", "function", "macro", "foreach", "while", "block", "return", "include",
                    "cmake_language", "externalproject_add", "fetchcontent_makeavailable"}:
            return []
        try:
            result.append((name, shlex.split(arguments)))
        except ValueError:
            return []
    return result


def cmake_linked_library(parent, child, error):
    """Find a linked static implementation library in a declared source subdirectory."""
    root = cmake_commands(read_local_text(str(parent), error))
    included = any(name == "add_subdirectory" and args and CMAKE_LITERAL.fullmatch(args[0])
                   and path_key(parent.parent / args[0]) == path_key(child.parent)
                   for name, args in root)
    if not included:
        return False
    commands = cmake_commands(read_local_text(str(child), error))
    if any(name not in {"project", "cmake_minimum_required", "add_library", "target_sources",
                        "target_include_directories", "target_compile_features", "target_compile_definitions",
                        "target_compile_options", "target_link_libraries"} for name, _ in commands):
        return False
    targets = {args[0] for name, args in commands if name == "add_library" and len(args) >= 3
               and args[1] in ("STATIC", "OBJECT") and "IMPORTED" not in args and CMAKE_LITERAL.fullmatch(args[0])}
    if not targets or sum(name == "add_library" for name, _ in commands) != len(targets):
        return False
    consumers = {args[0] for name, args in root if name in ("add_executable", "add_library") and args}
    linked = {target for name, args in root if name == "target_link_libraries" and args and args[0] in consumers
              for target in args[1:]}
    return targets <= linked


@dataclass
class Notes:
    signals: dict[str, str] = field(default_factory=dict)

    def has(self, *names: str) -> bool:
        return all(name in self.signals for name in names)


def read_local_text(path: str, error) -> str:
    source = io_path(path)
    try:
        info = source.lstat()
        if not stat.S_ISREG(info.st_mode) or is_link_info(info):
            return ""
        with open(str(source), encoding="utf-8-sig", errors="replace") as stream:
            return stream.read(8192)
    except OSError as problem:
        error(path, problem)
        return ""


def read_notes(paths, error) -> Notes:
    notes = Notes()
    for path in paths:
        text = read_local_text(path, error)
        for name, pattern in SIGNALS.items():
            if name not in notes.signals and any(
                not NEGATION.search(text[max(hit.start() - 24, 0):hit.start()])
                for hit in pattern.finditer(text)
            ):
                notes.signals[name] = path
    return notes


def declared_references(config_paths, observed, error):
    """Resolve only literal model/interpreter paths to files found by traversal."""
    for config in config_paths:
        folder = Path(config).parent
        for line in read_local_text(config, error).splitlines():
            match = REFERENCE_LINE.fullmatch(line)
            if not match:
                continue
            name, value = match.groups()
            value = value.strip().strip("\"'")
            if not value or any(char in value for char in ("%", "$", "*", "?", "\x00")) or "://" in value:
                continue
            local = Path(value.replace("\\", os.sep))
            if local.drive and not local.is_absolute():
                continue
            expected = "model" if name.casefold().startswith("model") else "runtime"
            if file := observed.get(path_key(folder / local)):
                path, role = file
                if role == expected:
                    yield path, role, config
