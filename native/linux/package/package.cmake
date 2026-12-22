# The .deb, which `cpack` makes in the build directory. It brings its own Qt,
# so it needs one that isn't the system's, such as Qt's own builds; the system
# libraries under it become the package's dependencies. The package is for
# systems at least as new as the one it is built on. Qt 6.10.1 is the first that
# can be told which plugins to bring.
#
# It has the name of the Electron app's package, so it takes that one's place
# when it is installed.

if(PIXVITTA_FLAVOR STREQUAL "dev" OR Qt6_VERSION VERSION_LESS 6.10.1)
    return()
endif()

set(CPACK_PACKAGING_INSTALL_PREFIX "/opt/${PIXVITTA_ID}")
set(PIXVITTA_PACKAGE_DIR "${CMAKE_CURRENT_BINARY_DIR}/package")

set_target_properties(pixvitta PROPERTIES OUTPUT_NAME "${PIXVITTA_ID}")
install(TARGETS pixvitta RUNTIME DESTINATION bin)
# Both kinds of desktop, and nothing for embedded devices or QML debuggers.
# The app's web requests are the core's, so Qt's network plugins stay out too.
qt_generate_deploy_qml_app_script(
    TARGET pixvitta
    OUTPUT_SCRIPT PIXVITTA_DEPLOY_SCRIPT
    NO_UNSUPPORTED_PLATFORM_ERROR
    NO_TRANSLATIONS
    INCLUDE_PLUGINS qxcb qwayland
    EXCLUDE_PLUGIN_TYPES egldeviceintegrations generic networkinformation qmltooling tls
)
install(SCRIPT "${PIXVITTA_DEPLOY_SCRIPT}")

configure_file("${CMAKE_CURRENT_LIST_DIR}/pixvitta.desktop.in" "${PIXVITTA_PACKAGE_DIR}/${PIXVITTA_ID}.desktop" @ONLY)
install(FILES "${PIXVITTA_PACKAGE_DIR}/${PIXVITTA_ID}.desktop" DESTINATION /usr/share/applications)
install(FILES "${PIXVITTA_ROOT}/assets/pixvitta${PIXVITTA_SUFFIX}-icon.svg"
    DESTINATION /usr/share/icons/hicolor/scalable/apps RENAME "${PIXVITTA_ID}.svg")
install(FILES "${PIXVITTA_ICON}"
    DESTINATION /usr/share/icons/hicolor/512x512@2/apps RENAME "${PIXVITTA_ID}.png")

find_package(Python3 REQUIRED COMPONENTS Interpreter)
install(CODE "
    execute_process(COMMAND \"${CMAKE_COMMAND}\" -E env \"RUSTC=${RUSTC}\" \"PATH=${PIXVITTA_CARGO_DIR}:$ENV{PATH}\"
        \"${Python3_EXECUTABLE}\" \"${CMAKE_CURRENT_SOURCE_DIR}/../licenses.py\" \"${PIXVITTA_PACKAGE_DIR}/copyright\"
        --qt \"${QT6_INSTALL_PREFIX}\"
        COMMAND_ERROR_IS_FATAL ANY)")
install(FILES "${PIXVITTA_PACKAGE_DIR}/copyright" DESTINATION "/usr/share/doc/${PIXVITTA_ID}")

foreach(script postinst postrm)
    configure_file("${CMAKE_CURRENT_LIST_DIR}/${script}.in" "${PIXVITTA_PACKAGE_DIR}/${script}" @ONLY
        FILE_PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()

set(CPACK_DEBIAN_PACKAGE_CONTROL_EXTRA "${PIXVITTA_PACKAGE_DIR}/postinst;${PIXVITTA_PACKAGE_DIR}/postrm")

# The APT repository the package adds, which the system then updates it from.
# Until there is a key to sign it with, the package adds none. A stable release
# on GitHub is a repository of its own, and "latest" is the newest of them;
# the nightly ones share one.
set(PIXVITTA_APT_KEY "${CMAKE_CURRENT_LIST_DIR}/repository-key.asc" CACHE FILEPATH
    "The public key the APT repository is signed with.")
set(releases "https://github.com/raulferrodrigues/pixvitta/releases")
if(PIXVITTA_FLAVOR STREQUAL "stable")
    set(PIXVITTA_APT_URL "${releases}/latest/download/" CACHE STRING "Where the APT repository is.")
else()
    set(PIXVITTA_APT_URL "${releases}/download/nightly-apt/" CACHE STRING "Where the APT repository is.")
endif()
if(EXISTS "${PIXVITTA_APT_KEY}")
    configure_file("${CMAKE_CURRENT_LIST_DIR}/pixvitta.sources.in" "${PIXVITTA_PACKAGE_DIR}/${PIXVITTA_ID}.sources" @ONLY)
    install(FILES "${PIXVITTA_PACKAGE_DIR}/${PIXVITTA_ID}.sources" DESTINATION /etc/apt/sources.list.d)
    install(FILES "${PIXVITTA_APT_KEY}" DESTINATION /etc/apt/keyrings RENAME "${PIXVITTA_ID}.asc")
    # So that an update keeps what the user changes in them, or that they are
    # gone. Both, as removing the package leaves these, and a repository
    # without its key makes the system complain.
    file(WRITE "${PIXVITTA_PACKAGE_DIR}/conffiles"
        "/etc/apt/sources.list.d/${PIXVITTA_ID}.sources\n/etc/apt/keyrings/${PIXVITTA_ID}.asc\n")
    list(APPEND CPACK_DEBIAN_PACKAGE_CONTROL_EXTRA "${PIXVITTA_PACKAGE_DIR}/conffiles")
else()
    message(STATUS "The package adds no APT repository: there is no ${PIXVITTA_APT_KEY}.")
endif()

string(REPLACE " " "-" PIXVITTA_FILE_NAME "${PIXVITTA_PRODUCT_NAME}")
set(CPACK_GENERATOR DEB)
set(CPACK_STRIP_FILES ON)
set(CPACK_INSTALL_DEFAULT_DIRECTORY_PERMISSIONS
    OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
set(CPACK_PACKAGE_NAME "${PIXVITTA_ID}")
set(CPACK_PACKAGE_VENDOR "Raul Rodrigues")
set(CPACK_PACKAGE_CONTACT "Raul Rodrigues <48070394+raulferrodrigues@users.noreply.github.com>")
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "A lightweight desktop image and video viewer.")
set(CPACK_PACKAGE_HOMEPAGE_URL "https://github.com/raulferrodrigues/pixvitta")
set(CPACK_DEBIAN_PACKAGE_NAME "${PIXVITTA_ID}")
# A "~" sorts before the release, as a nightly version should.
string(REPLACE "-" "~" CPACK_DEBIAN_PACKAGE_VERSION "${PIXVITTA_VERSION}")
set(CPACK_DEBIAN_PACKAGE_SECTION graphics)
set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS ON)
execute_process(COMMAND dpkg --print-architecture
    OUTPUT_VARIABLE CPACK_DEBIAN_PACKAGE_ARCHITECTURE OUTPUT_STRIP_TRAILING_WHITESPACE)
set(CPACK_PACKAGE_FILE_NAME "${PIXVITTA_FILE_NAME}-${PIXVITTA_VERSION}-${CPACK_DEBIAN_PACKAGE_ARCHITECTURE}")
include(CPack)
