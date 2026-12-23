// Linked into host verification harnesses. Count ordinary, array and over-aligned C++
// allocations on the calling thread. This does not intercept raw C mallocs.
#include <cstdlib>
#include <new>

namespace {
thread_local bool measuring = false;
thread_local unsigned allocations = 0;

void* allocate(std::size_t bytes, std::size_t alignment = 0) {
    if (measuring) ++allocations;
    if (!bytes) bytes = 1;
    void* ptr = nullptr;
    if (alignment == 0)
        ptr = std::malloc(bytes);
    else if (posix_memalign(&ptr, alignment, bytes) != 0)
        ptr = nullptr;
    if (ptr == nullptr) throw std::bad_alloc();
    return ptr;
}
}

void* operator new(std::size_t size) { return allocate(size); }
void* operator new[](std::size_t size) { return allocate(size); }
void* operator new(std::size_t size, std::align_val_t align) { return allocate(size, std::size_t(align)); }
void* operator new[](std::size_t size, std::align_val_t align) { return allocate(size, std::size_t(align)); }
void operator delete(void* ptr) noexcept { std::free(ptr); }
void operator delete[](void* ptr) noexcept { std::free(ptr); }
void operator delete(void* ptr, std::size_t) noexcept { std::free(ptr); }
void operator delete[](void* ptr, std::size_t) noexcept { std::free(ptr); }
void operator delete(void* ptr, std::align_val_t) noexcept { std::free(ptr); }
void operator delete[](void* ptr, std::align_val_t) noexcept { std::free(ptr); }
void operator delete(void* ptr, std::size_t, std::align_val_t) noexcept { std::free(ptr); }
void operator delete[](void* ptr, std::size_t, std::align_val_t) noexcept { std::free(ptr); }

namespace mud::probe {
void start() { allocations = 0; measuring = true; }
unsigned finish() { measuring = false; return allocations; }
}
