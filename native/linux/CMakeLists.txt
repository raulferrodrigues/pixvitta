cmake_minimum_required(VERSION 3.23)
project(pixvitta LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# Qt, and the system libraries the core's bundled libmpv links (libva, EGL,
# PulseAudio and so on), come from the system's packages, which only the
# system's pkg-config sees. Look for it in the system directories first, so one that
# another package manager (such as Homebrew) puts ahead on PATH isn't used.
# Qt's package files call pkg-config too, so this comes before them.
# -DPKG_CONFIG_EXECUTABLE or the PKG_CONFIG environment variable still win.
if("$ENV{PKG_CONFIG}" STREQUAL "")
    find_program(PKG_CONFIG_EXECUTABLE NAMES pkg-config pkgconf
        PATHS /usr/bin /bin NO_DEFAULT_PATH)
endif()

# find_package also searches the prefix of each PATH entry ending in bin, so
# with Homebrew ahead on PATH its config-mode packages would win over the
# system's, and the app would load Homebrew's libraries. Ignore its prefix.
# This doesn't stop find_program finding rustup in Homebrew's bin on PATH.
# To use a Homebrew library anyway, pass
# -DCMAKE_PREFIX_PATH=<homebrew>/opt/<formula>, or -DCMAKE_IGNORE_PREFIX_PATH=
# (empty) to search all of Homebrew again.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND NOT DEFINED CMAKE_IGNORE_PREFIX_PATH)
    if(NOT "$ENV{HOMEBREW_PREFIX}" STREQUAL "")
        set(CMAKE_IGNORE_PREFIX_PATH "$ENV{HOMEBREW_PREFIX}")
    else()
        set(CMAKE_IGNORE_PREFIX_PATH /home/linuxbrew/.linuxbrew)
    endif()
endif()

find_package(Qt6 6.4 REQUIRED COMPONENTS DBus Gui OpenGL Qml Quick)
find_package(Threads REQUIRED)
find_package(PkgConfig)
if(NOT PKG_CONFIG_FOUND)
    message(FATAL_ERROR "pkg-config not found. Install it (on Ubuntu: sudo apt install pkg-config).")
endif()

pkg_check_modules(XCB REQUIRED IMPORTED_TARGET xcb)

qt_standard_project_setup()

# What this build is. Builds of different flavors install and run side by
# side, each with its own name, icon, settings and cache. The version is the
# project's own unless CI gives a nightly one.
set(PIXVITTA_FLAVOR dev CACHE STRING "stable, nightly or dev.")
set_property(CACHE PIXVITTA_FLAVOR PROPERTY STRINGS stable nightly dev)
set(PIXVITTA_VERSION "" CACHE STRING "The version, if not the one in package.json.")
set(PIXVITTA_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../..")
if(PIXVITTA_VERSION STREQUAL "")
    file(READ "${PIXVITTA_ROOT}/package.json" PIXVITTA_PACKAGE_JSON)
    string(JSON PIXVITTA_VERSION GET "${PIXVITTA_PACKAGE_JSON}" version)
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${PIXVITTA_ROOT}/package.json")
endif()
if(PIXVITTA_FLAVOR STREQUAL "stable")
    set(PIXVITTA_PRODUCT_NAME "Pixvitta")
    set(PIXVITTA_SUFFIX "")
elseif(PIXVITTA_FLAVOR STREQUAL "nightly")
    set(PIXVITTA_PRODUCT_NAME "Pixvitta Nightly")
    set(PIXVITTA_SUFFIX "-nightly")
elseif(PIXVITTA_FLAVOR STREQUAL "dev")
    set(PIXVITTA_PRODUCT_NAME "Pixvitta Dev")
    set(PIXVITTA_SUFFIX "-dev")
else()
    message(FATAL_ERROR "PIXVITTA_FLAVOR is \"${PIXVITTA_FLAVOR}\", not stable, nightly or dev.")
endif()
set(PIXVITTA_ID "pixvitta${PIXVITTA_SUFFIX}")
set(PIXVITTA_DATA_NAME "pixvitta-native${PIXVITTA_SUFFIX}")
string(REPLACE "-" "." PIXVITTA_BUS_NAME "com.raulrodrigues.${PIXVITTA_ID}")
configure_file(src/buildinfo.h.in buildinfo.h @ONLY)

# The Rust core, built by cargo as a static library. Cargo decides what is
# out of date, so the step runs on every build and is quick when nothing
# changed.
set(PIXVITTA_CORE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../core")
set(PIXVITTA_CORE_TARGET_DIR "${CMAKE_CURRENT_BINARY_DIR}/cargo")
set(PIXVITTA_CORE_LIB "${PIXVITTA_CORE_TARGET_DIR}/release/libpixvitta_core.a")
find_program(CARGO cargo HINTS "$ENV{HOME}/.cargo/bin")
if(NOT CARGO)
    # rustup installed by a package manager (Homebrew, for one) doesn't put
    # cargo on PATH or in ~/.cargo/bin, so ask rustup where its toolchain is.
    find_program(RUSTUP rustup HINTS "$ENV{HOME}/.cargo/bin")
    if(RUSTUP)
        execute_process(COMMAND "${RUSTUP}" which cargo
            WORKING_DIRECTORY "${PIXVITTA_CORE_DIR}"
            OUTPUT_VARIABLE PIXVITTA_RUSTUP_CARGO
            OUTPUT_STRIP_TRAILING_WHITESPACE
            ERROR_QUIET)
        if(EXISTS "${PIXVITTA_RUSTUP_CARGO}")
            set(CARGO "${PIXVITTA_RUSTUP_CARGO}" CACHE FILEPATH "Path to cargo." FORCE)
        endif()
    endif()
endif()
if(NOT CARGO)
    message(FATAL_ERROR "cargo not found. Install Rust through rustup (https://rustup.rs) and run "
        "'rustup default stable', or pass -DCARGO=/path/to/cargo.")
endif()
# Cargo finds rustc on PATH, which may not hold the toolchain CARGO points at.
get_filename_component(PIXVITTA_CARGO_DIR "${CARGO}" DIRECTORY)
find_program(RUSTC rustc HINTS "${PIXVITTA_CARGO_DIR}" REQUIRED)

# The core's build writes the system libraries its bundled libmpv needs
# (libva, EGL, PulseAudio and so on) here, as linker flags. It gets the
# system's pkg-config, found above, for the bundled libraries' builds.
# cpack builds too, with DESTDIR set for the app's files; the bundled
# libraries would end up in the package.
set(PIXVITTA_CORE_SYSTEM_LIBS "${CMAKE_CURRENT_BINARY_DIR}/core-system-libs.txt")

add_custom_target(pixvitta_core_build
    COMMAND "${CMAKE_COMMAND}" -E env --unset=DESTDIR
        "RUSTC=${RUSTC}"
        "PIXVITTA_CORE_SYSTEM_LIBS=${PIXVITTA_CORE_SYSTEM_LIBS}"
        "PKG_CONFIG=${PKG_CONFIG_EXECUTABLE}"
        "PIXVITTA_VERSION=${PIXVITTA_VERSION}"
        "${CARGO}" build --release
        --manifest-path "${PIXVITTA_CORE_DIR}/Cargo.toml"
        --target-dir "${PIXVITTA_CORE_TARGET_DIR}"
    BYPRODUCTS "${PIXVITTA_CORE_LIB}" "${PIXVITTA_CORE_SYSTEM_LIBS}"
    USES_TERMINAL
)

add_library(pixvitta_core STATIC IMPORTED)
set_target_properties(pixvitta_core PROPERTIES
    IMPORTED_LOCATION "${PIXVITTA_CORE_LIB}"
    INTERFACE_INCLUDE_DIRECTORIES "${PIXVITTA_CORE_DIR}/include"
)
add_dependencies(pixvitta_core pixvitta_core_build)
# A static library can't carry its dynamic links: the system libraries
# under the core's libmpv, read at link time from the file the core's build
# writes (a linker response file), and the C++ standard library, which
# libheif, its decoder for HEIC and AVIF, needs.
target_link_libraries(pixvitta_core INTERFACE "-Wl,@${PIXVITTA_CORE_SYSTEM_LIBS}"
    Threads::Threads ${CMAKE_DL_LIBS} m stdc++)

qt_add_executable(pixvitta
    src/main.cpp
)

foreach(singleton Icons Options Theme Ui)
    set_source_files_properties(qml/${singleton}.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
endforeach()
set(PIXVITTA_ICON "${PIXVITTA_ROOT}/assets/pixvitta${PIXVITTA_SUFFIX}-icon.png")
set_source_files_properties("${PIXVITTA_ICON}" PROPERTIES QT_RESOURCE_ALIAS icon.png)

qt_add_qml_module(pixvitta
    URI Pixvitta
    VERSION 1.0
    RESOURCE_PREFIX /qt/qml
    QML_FILES
        qml/AddSourceField.qml
        qml/BusyIcon.qml
        qml/Button.qml
        qml/ClassicLayout.qml
        qml/ContinuousView.qml
        qml/ControlButtons.qml
        qml/Dialog.qml
        qml/DialogFrame.qml
        qml/DigitText.qml
        qml/DownloadBadge.qml
        qml/DownloadsPanel.qml
        qml/ErrorNotice.qml
        qml/FilenameFlash.qml
        qml/Filmstrip.qml
        qml/FlavorBadge.qml
        qml/FocusMemory.qml
        qml/FocusRing.qml
        qml/Icon.qml
        qml/IconButton.qml
        qml/Icons.qml
        qml/ImmersiveLayout.qml
        qml/LoadingOverlay.qml
        qml/Main.qml
        qml/MediaArea.qml
        qml/MediaError.qml
        qml/MediaMenu.qml
        qml/Menu.qml
        qml/MenuGesture.qml
        qml/MenuItem.qml
        qml/MenuLabel.qml
        qml/MenuSeparator.qml
        qml/MixMenu.qml
        qml/MixName.qml
        qml/MixNameField.qml
        qml/Options.qml
        qml/PrimaryButton.qml
        qml/RateLimitDialog.qml
        qml/ReplaceDialog.qml
        qml/RevealZone.qml
        qml/ScrollArea.qml
        qml/ScrollBar.qml
        qml/SectionHeading.qml
        qml/Select.qml
        qml/SettingsDialog.qml
        qml/ShortcutsList.qml
        qml/SignInDialog.qml
        qml/Slider.qml
        qml/SourcesPanel.qml
        qml/Spinner.qml
        qml/StartScreen.qml
        qml/Switch.qml
        qml/TextField.qml
        qml/Theme.qml
        qml/ToolTip.qml
        qml/Ui.qml
        qml/VideoControls.qml
        qml/WebDialog.qml
        qml/WebForm.qml
        qml/ZoomGestures.qml
    RESOURCES
        ${PIXVITTA_ICON}
    SOURCES
        src/bench.h
        src/build.h
        src/corehandles.h
        src/desktopplayback.h src/desktopplayback.cpp
        src/desktopsettings.h src/desktopsettings.cpp
        src/downloads.h src/downloads.cpp
        src/imageitem.h src/imageitem.cpp
        src/keyring.h src/keyring.cpp
        src/medialist.h src/medialist.cpp
        src/pointerwatcher.h src/pointerwatcher.cpp
        src/runningapp.h src/runningapp.cpp
        src/scrolllayout.h src/scrolllayout.cpp
        src/settings.h src/settings.cpp
        src/updates.h src/updates.cpp
        src/videoitem.h src/videoitem.cpp
        src/viewer.h src/viewer.cpp
)

# Keep the core's symbols, its bundled libraries' included, out of the
# executable's exports. Otherwise the bundled FreeType would replace the
# system's under the system's fontconfig, and the bundled FFmpeg could
# clash with a system copy another library loads.
target_link_options(pixvitta PRIVATE "LINKER:--exclude-libs,libpixvitta_core.a")

# The generated QML type registrations include the headers by name.
target_include_directories(pixvitta PRIVATE src "${CMAKE_CURRENT_BINARY_DIR}")

target_link_libraries(pixvitta PRIVATE
    Qt6::DBus
    Qt6::Gui
    Qt6::OpenGL
    Qt6::Qml
    Qt6::Quick
    PkgConfig::XCB
    pixvitta_core
)

# Timing points for native/bench. Never on in a build that ships.
option(PIXVITTA_BENCH "Write timings to $PIXVITTA_BENCH_LOG." OFF)
if(PIXVITTA_BENCH)
    if(NOT PIXVITTA_FLAVOR STREQUAL "dev")
        message(FATAL_ERROR "PIXVITTA_BENCH is only for development builds.")
    endif()
    target_compile_definitions(pixvitta PRIVATE PIXVITTA_BENCH)
endif()

include(package/package.cmake)
