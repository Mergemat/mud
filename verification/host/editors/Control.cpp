#include <new>

extern "C" void exerciseAllocations() {
    void* (*volatile scalar)(std::size_t) = &::operator new;
    void* (*volatile array)(std::size_t) = &::operator new[];
    void* (*volatile aligned)(std::size_t, std::align_val_t) = &::operator new;
    ::operator delete(scalar(37));
    ::operator delete[](array(97));
    ::operator delete(aligned(128, std::align_val_t(64)), std::align_val_t(64));
}
