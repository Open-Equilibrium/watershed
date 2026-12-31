add_library(page_webview2 STATIC "page_webview2.cpp")
target_compile_features(page_webview2 PRIVATE cxx_std_20)
target_compile_options(page_webview2 PRIVATE /EHsc /utf-8 /await:strict)
target_compile_definitions(page_webview2 PRIVATE UNICODE _UNICODE NOMINMAX WIN32_LEAN_AND_MEAN _SILENCE_ALL_CXX20_DEPRECATION_WARNINGS)
target_include_directories(page_webview2 PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/third")
target_link_directories(page_webview2 PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/third")
target_link_libraries(page_webview2 PRIVATE flutter flutter_wrapper_app WebView2LoaderStatic.lib d3d11.lib dxgi.lib windowsapp.lib shlwapi.lib version.lib)

target_link_libraries(${BINARY_NAME} PRIVATE page_webview2)
