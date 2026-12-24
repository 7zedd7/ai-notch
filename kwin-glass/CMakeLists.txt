# The notch's "Glass" theme: a KWin effect that bends what is behind the notch, as a lens does.
cmake_minimum_required(VERSION 3.20)
project(ai_notch_glass CXX)
set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
if(NOT CMAKE_BUILD_TYPE)
  set(CMAKE_BUILD_TYPE Release)
endif()
if(NOT EXISTS /usr/include/vulkan/vulkan.h)
  # KWin's own headers ask for those of Vulkan, for this one name; nothing here uses it
  set(Vulkan_INCLUDE_DIR ${CMAKE_BINARY_DIR}/no-vulkan)
  file(WRITE ${Vulkan_INCLUDE_DIR}/vulkan/vulkan_core.h "typedef int VkFormat;\n")
endif()
find_package(Qt6 REQUIRED COMPONENTS Widgets)
find_package(KWin REQUIRED)
# As the notch asks for it (`LENS` in daemon.rs). A running KWin keeps what it has loaded once under a name, so a version
# that a notch cannot use like the one before gets another name.
set(EFFECT ai_notch_glass3)
add_library(${EFFECT} MODULE glass.cpp)
set_target_properties(${EFFECT} PROPERTIES PREFIX "") # KWin finds an effect by its file name
set_property(SOURCE glass.cpp APPEND PROPERTY OBJECT_DEPENDS "${CMAKE_SOURCE_DIR}/glass.frag")
target_link_libraries(${EFFECT} PRIVATE KWin::kwin)
set(EFFECTS /usr/lib/qt6/plugins/kwin/effects/plugins)
install(TARGETS ${EFFECT} DESTINATION ${EFFECTS})
install(CODE "file(REMOVE \"\$ENV{DESTDIR}${EFFECTS}/ai_notch_glass.so\" \"\$ENV{DESTDIR}${EFFECTS}/ai_notch_glass2.so\")") # the versions before
