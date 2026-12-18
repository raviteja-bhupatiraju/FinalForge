cmake_minimum_required(VERSION 3.16)
project(ccl_qtshim LANGUAGES CXX)

# The Qt 6 Widgets shim of CCL's Qt widgetset (see ccl_qt.h).
#   cmake -S . -B build -DCMAKE_PREFIX_PATH=/path/to/Qt/6.8.3/gcc_64 && cmake --build build
# Produces libccl_qtshim.so / ccl_qtshim.dll / libccl_qtshim.dylib.
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_AUTOMOC OFF)

find_package(Qt6 6.2 REQUIRED COMPONENTS Widgets)

add_library(ccl_qtshim SHARED ccl_qt.cpp ccl_qt.h)
target_link_libraries(ccl_qtshim PRIVATE Qt6::Widgets)
set_target_properties(ccl_qtshim PROPERTIES
    BUILD_RPATH_USE_ORIGIN ON
    INSTALL_RPATH "$ORIGIN")
if(APPLE)
    set_target_properties(ccl_qtshim PROPERTIES INSTALL_RPATH "@loader_path")
endif()
install(TARGETS ccl_qtshim LIBRARY DESTINATION lib RUNTIME DESTINATION bin)
