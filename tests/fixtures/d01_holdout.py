"""Frozen candidate-only families and annotations, prepared before D02."""

from tests.d01_samples import sample


SAMPLES = {
    # Android platform tools. The SDK marker and independent distribution
    # distinguish the first ADB from the Android viewer's private copy.
    "H01": sample({
        "SDK/platform-tools/source.properties": "Pkg.Desc=Android SDK Platform-Tools",
        "SDK/platform-tools/adb.exe": "",
        "SDK/platform-tools/fastboot.exe": "",
        "Viewer/Viewer.exe": "",
        "Viewer/device/adb.exe": "",
        "Viewer/start.bat": "device\\adb.exe start-server & Viewer.exe",
    }, groups=(("SDK/platform-tools", "tool", None), ("Viewer", "app", None)),
        installed=(("Viewer", "Viewer", "Synthetic publisher", "Viewer/Viewer.exe"),),
        owned=(("Viewer", "Viewer/device/adb.exe"),),
        forbidden_owned=(("Viewer", "SDK/platform-tools/adb.exe"),)),
    # Native CMake workspace. A linked implementation library with its own
    # manifest is a constituent of the editor, beside an independently used tool.
    "H02": sample({
        "Workspace/Editor/CMakeLists.txt": "project(Editor)\nadd_subdirectory(codec)\nadd_executable(editor main.cpp)\ntarget_link_libraries(editor PRIVATE codec)",
        "Workspace/Editor/README.md": "Build the editor with CMake, then open a local clip.",
        "Workspace/Editor/main.cpp": "",
        "Workspace/Editor/codec/CMakeLists.txt": "add_library(codec STATIC codec.cpp)",
        "Workspace/Editor/codec/codec.cpp": "",
        "Workspace/Verifier/CMakeLists.txt": "project(Verifier)\nadd_executable(verify main.cpp)",
        "Workspace/Verifier/README.md": "Independent verifier. Build it with CMake and run verify.",
        "Workspace/Verifier/main.cpp": "",
    }, groups=(("Workspace/Editor", "project", None), ("Workspace/Verifier", "project", None))),
}
