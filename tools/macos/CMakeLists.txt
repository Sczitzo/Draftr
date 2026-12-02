cmake_minimum_required(VERSION 3.21)
project(draftr_whisper_worker LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_OSX_ARCHITECTURES "arm64" CACHE STRING "" FORCE)
set(CMAKE_OSX_DEPLOYMENT_TARGET "14.2" CACHE STRING "" FORCE)

if(NOT DEFINED WHISPER_SRC_DIR OR NOT EXISTS "${WHISPER_SRC_DIR}/CMakeLists.txt")
    message(FATAL_ERROR "WHISPER_SRC_DIR must point to ggml-org/whisper.cpp checkout")
endif()

set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_TESTS OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
set(WHISPER_BUILD_SERVER OFF CACHE BOOL "" FORCE)
set(GGML_METAL ON CACHE BOOL "" FORCE)
set(GGML_METAL_EMBED_LIBRARY ON CACHE BOOL "" FORCE)
set(GGML_NATIVE OFF CACHE BOOL "" FORCE)

add_subdirectory("${WHISPER_SRC_DIR}" "${CMAKE_BINARY_DIR}/whisper_cpp" EXCLUDE_FROM_ALL)

add_executable(draftr-whisper-worker whisper_worker.cpp)
target_link_libraries(draftr-whisper-worker PRIVATE whisper)
set_target_properties(draftr-whisper-worker PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/bin"
)
