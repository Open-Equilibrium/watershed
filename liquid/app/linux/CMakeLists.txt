cmake_minimum_required(VERSION 3.13)
project(runner LANGUAGES CXX)

set(BINARY_NAME "liquid")
set(APPLICATION_ID "org.openequilibrium.liquid")

cmake_policy(SET CMP0063 NEW)

set(CMAKE_INSTALL_RPATH "$ORIGIN/lib")

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
  set(CMAKE_BUILD_TYPE "Debug" CACHE STRING "Flutter build mode" FORCE)
endif()

function(APPLY_STANDARD_SETTINGS TARGET)
  target_compile_features(${TARGET} PUBLIC cxx_std_14)
  target_compile_options(${TARGET} PRIVATE -Wall -Werror)
  target_compile_options(${TARGET} PRIVATE "$<$<NOT:$<CONFIG:Debug>>:-O3>")
  target_compile_definitions(${TARGET} PRIVATE "$<$<NOT:$<CONFIG:Debug>>:NDEBUG>")
endfunction()

set(FLUTTER_MANAGED_DIR "${CMAKE_CURRENT_SOURCE_DIR}/flutter")
add_subdirectory(${FLUTTER_MANAGED_DIR})

find_package(PkgConfig REQUIRED)
pkg_check_modules(GTK REQUIRED IMPORTED_TARGET gtk+-3.0)
pkg_check_modules(WEBKIT REQUIRED IMPORTED_TARGET webkit2gtk-4.1)
pkg_check_modules(ENCHANT REQUIRED IMPORTED_TARGET enchant-2)

add_executable(${BINARY_NAME}
  "runner/main.cc"
  "runner/key_order.cc"
  "runner/channels.cc"
  "runner/clipboard.cc"
  "runner/image_fit.cc"
  "runner/desktop.cc"
  "runner/spelling.cc"
  "runner/spelling_channel.cc"
  "runner/web.cc"
  "runner/selection.cc"
  "runner/areas.cc"
  "${FLUTTER_MANAGED_DIR}/generated_plugin_registrant.cc"
)
apply_standard_settings(${BINARY_NAME})
target_compile_features(${BINARY_NAME} PRIVATE cxx_std_17)
target_link_options(${BINARY_NAME} PRIVATE "-Wl,--export-dynamic-symbol=liquid_web_hold"
  "-Wl,--export-dynamic-symbol=gtk_im_context_filter_keypress"
  "-Wl,--export-dynamic-symbol=gtk_clipboard_set_with_data" "-Wl,--export-dynamic-symbol=gtk_clipboard_clear")
target_compile_definitions(${BINARY_NAME} PRIVATE APPLICATION_ID="${APPLICATION_ID}")
target_link_libraries(${BINARY_NAME} PRIVATE flutter PkgConfig::GTK PkgConfig::WEBKIT PkgConfig::ENCHANT ${CMAKE_DL_LIBS})
target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}")
add_dependencies(${BINARY_NAME} flutter_assemble)
pkg_check_modules(EPOXY REQUIRED IMPORTED_TARGET epoxy)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::EPOXY)
set_target_properties(${BINARY_NAME} PROPERTIES
  RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/intermediates_do_not_run")

get_filename_component(REPOSITORY "${CMAKE_SOURCE_DIR}/../../.." ABSOLUTE)
add_custom_target(viewers ALL
  COMMAND sha256sum --check --status engine/installed.txt
  WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}/../assets/office")
add_dependencies(flutter_assemble viewers)
add_custom_target(liq ALL
  COMMAND cargo build --release --locked -p liquid-cli --bin liq --target-dir "${REPOSITORY}/target"
  COMMAND cargo build --release --locked -p liquid-app-runtime --bin liquid-app-worker
    --features worker --target-dir "${REPOSITORY}/target"
  WORKING_DIRECTORY "${REPOSITORY}"
  USES_TERMINAL)

set(CMAKE_BUILD_WITH_INSTALL_RPATH ON)
set(CMAKE_INSTALL_RPATH "$ORIGIN")
include(flutter/generated_plugins.cmake)

set(BUILD_BUNDLE_DIR "${PROJECT_BINARY_DIR}/bundle")
if(CMAKE_INSTALL_PREFIX_INITIALIZED_TO_DEFAULT)
  set(CMAKE_INSTALL_PREFIX "${BUILD_BUNDLE_DIR}" CACHE PATH "The bundle" FORCE)
endif()
set(INSTALL_BUNDLE_DATA_DIR "${CMAKE_INSTALL_PREFIX}/data")
set(INSTALL_BUNDLE_LIB_DIR "${CMAKE_INSTALL_PREFIX}/lib")

install(CODE "file(REMOVE_RECURSE \"${BUILD_BUNDLE_DIR}/\")" COMPONENT Runtime)
install(TARGETS ${BINARY_NAME} RUNTIME DESTINATION "${CMAKE_INSTALL_PREFIX}" COMPONENT Runtime)
install(PROGRAMS "${REPOSITORY}/target/release/liq" "${REPOSITORY}/target/release/liquid-app-worker"
  DESTINATION "${CMAKE_INSTALL_PREFIX}" COMPONENT Runtime)
install(FILES "../assets/web.json" DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)
install(FILES "${FLUTTER_ICU_DATA_FILE}"
  DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)
install(FILES "${FLUTTER_LIBRARY}" ${PLUGIN_BUNDLED_LIBRARIES}
  DESTINATION "${INSTALL_BUNDLE_LIB_DIR}" COMPONENT Runtime)
install(DIRECTORY "${PROJECT_BUILD_DIR}native_assets/linux/"
  DESTINATION "${INSTALL_BUNDLE_LIB_DIR}" COMPONENT Runtime)
install(DIRECTORY "${PROJECT_BUILD_DIR}/flutter_assets"
  DESTINATION "${INSTALL_BUNDLE_DATA_DIR}" COMPONENT Runtime)
if(NOT CMAKE_BUILD_TYPE MATCHES "Debug")
  install(FILES "${AOT_LIBRARY}" DESTINATION "${INSTALL_BUNDLE_LIB_DIR}" COMPONENT Runtime)
endif()
