cmake_minimum_required(VERSION 3.22)
project(MUDPortable LANGUAGES C CXX)
set(MUD_GENERATED "${CMAKE_CURRENT_LIST_DIR}/../../generated" CACHE PATH "Output from mud build --portable")
add_subdirectory(.. product)
