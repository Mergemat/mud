#include <cassert>
#include <cstdlib>
#include <new>

static unsigned allocations = 0;
void* operator new(std::size_t n) {
    ++allocations;
    if (auto p = std::malloc(n ? n : 1)) return p;
    throw std::bad_alloc{};
}
void operator delete(void* p) noexcept { std::free(p); }
void* operator new[](std::size_t n) { return ::operator new(n); }
void operator delete[](void* p) noexcept { ::operator delete(p); }

// Closed-form gate equations for the one-cell fixtures, evaluated in double.
struct Reference {
    double h = 0, cell = 0;
    double step(double x, bool lstm) {
        if (lstm) {
            cell = 0.5 * (cell + std::tanh(x + 0.4 * h));
            h = 0.5 * std::tanh(cell);
        } else {
            h = 0.5 * (h + std::tanh(x + 0.5 * (0.25 * h + 0.1)));
        }
        return h;
    }
};

template<class K>
void test(bool lstm) {
    K kernel;
    kernel.prepare(48000);
    const auto before = allocations;
    constexpr int n = 701;
    for (int block : {1, 17, 128, n}) {
        kernel.reset();
        Reference left, right;
        float a[n], b[n];
        double x[n], y[n];
        for (int i=0; i<n; ++i) {
            a[i] = float(std::sin(0.04*i));
            b[i] = float(std::cos(0.136*i));
            x[i] = left.step(a[i], lstm);
            y[i] = right.step(b[i], lstm);
        }
        for (int i=0; i<n; i+=block)
            kernel.process(a+i, b+i, std::min(block,n-i), nullptr);
        for (int i=0; i<n; ++i) {
            assert(std::abs(a[i] - (x[i] + 0.5*y[i])) < 2e-6);
            assert(std::abs(b[i] - (y[i] + 0.5*x[i])) < 2e-6);
        }
        assert(!kernel.faults && allocations == before);
    }
}

int main() {
    test<g::Kernel>(false);
    test<l::Kernel>(true);
    q::Kernel kernel;
    kernel.prepare(48000);
    const auto before = allocations;
    float x[512] = {1};
    for (float factor : {1.f, 2.f, 1.f})
        kernel.process(x,nullptr,512,&factor);
    assert(!kernel.faults && allocations == before);
}
