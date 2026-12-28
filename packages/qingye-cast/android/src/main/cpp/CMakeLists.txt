cmake_minimum_required(VERSION 3.22)
project(qingye_cast C)
include(FetchContent)
set(LIBSRTP_TEST_APPS OFF CACHE BOOL "" FORCE)
set(ENABLE_WARNINGS_AS_ERRORS OFF CACHE BOOL "" FORCE)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
FetchContent_Declare(srtp
    URL https://codeload.github.com/cisco/libsrtp/tar.gz/refs/tags/v2.7.0
    URL_HASH SHA256=54facb1727a557c2a76b91194dcb2d0a453aaf8e2d0cbbf1e3c2848c323e28ad)
FetchContent_MakeAvailable(srtp)
add_library(cast_srtp SHARED protect.c)
target_link_libraries(cast_srtp PRIVATE srtp2)
