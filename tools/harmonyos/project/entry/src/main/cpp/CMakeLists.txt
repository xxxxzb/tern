cmake_minimum_required(VERSION 3.13)
project(tern_entry LANGUAGES C)

set(TERN_LIB_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../../libs/${OHOS_ARCH}")
if(NOT EXISTS "${TERN_LIB_DIR}/libtern.so")
    message(FATAL_ERROR "Build entry/libs/arm64-v8a/libtern.so before assembling the HAP")
endif()

add_library(entry SHARED entry.c services.c accessibility.c)
set_target_properties(entry PROPERTIES SKIP_BUILD_RPATH TRUE)
target_compile_options(entry PRIVATE "-ffile-prefix-map=${CMAKE_CURRENT_SOURCE_DIR}=." "$<$<CONFIG:Release>:-Os>")
target_link_directories(entry PRIVATE "${TERN_LIB_DIR}")
target_link_libraries(entry PRIVATE libace_napi.z.so libace_ndk.z.so tern)
set_property(TARGET entry APPEND PROPERTY LINK_DEPENDS "${TERN_LIB_DIR}/libtern.so")
