# A DAW may load many Blood runtimes in one process. Keep the archive's
# C symbols private to this shared object.
target_link_options(MUDProduct_VST3 PRIVATE "LINKER:--exclude-libs,ALL")
