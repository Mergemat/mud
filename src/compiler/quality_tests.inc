#include <cassert>
#include <new>
#include <cstdlib>
static unsigned allocations = 0;
void* operator new(std::size_t n) {
    ++allocations;
    if (auto p = std::malloc(n ? n : 1)) return p;
    throw std::bad_alloc{};
}
void operator delete(void* p) noexcept { std::free(p); }
void* operator new[](std::size_t n) { return ::operator new(n); }
void operator delete[](void* p) noexcept { ::operator delete(p); }

int main() {
    constexpr int n = 8192, delay = live::Kernel::latencySamples;
    static_assert(delay == 79);
    live::Kernel k;
    k.prepare(48000);
    const auto before = allocations;
    float left[n], right[n], tap[n], ref[n];
    for (float f : {1,2,4,8,16,32}) {
        k.reset();
        std::fill_n(left,n,0.f);
        left[0] = 1;
        k.process(left,nullptr,n,&f,tap,nullptr,0);
        assert(std::max_element(left,left+n) == left+delay);
        assert(std::memcmp(left,tap,sizeof(left)) == 0);
    }

    // Switch with nonzero input, including more requests than completed
    // fades. Identical frame schedules must survive arbitrary block splits.
    for (int block : {1,31,128,1024}) {
        k.reset();
        for (int i=0; i<n; ++i) {
            left[i] = 0.25f;
            right[i] = float(std::sin(0.093*i));
        }
        int i = 0;
        while (i<n) {
            int event = i/137;
            int len = std::min({n-i,block,(event+1)*137-i});
            float f = float(1 << (event%6));
            k.process(left+i,right+i,len,&f,tap+i,nullptr,0);
            i += len;
        }
        for (int t=delay+90;t<n;++t) {
            assert(std::abs(left[t]-std::sin(0.093*(t-delay))) < 0.0001);
            assert(std::abs(right[t]-0.25) < 0.00001);
            assert(tap[t] == left[t]);
        }
        if (block == 1) std::memcpy(ref,left,sizeof(left));
        else assert(std::memcmp(ref,left,sizeof(left)) == 0);
        assert(k.faults == 0);
    }

    history::Kernel state;
    state.prepare(48000);
    float settings[] = {1,0};
    state.process(left,nullptr,128,settings,tap,nullptr,0);
    settings[1] = 1;
    for (int pos=128;pos<n;pos+=128) {
        settings[0] = float(1 << ((pos/640)%5));
        state.process(left+pos,nullptr,128,settings,tap+pos,nullptr,0);
    }
    for (int i=300;i<n;++i) {
        const double t = (i-40+1)/48000.;
        assert(std::abs(left[i]-(t + std::min(1.,(i-40+1-128)/4800.))) < 0.001);
        assert(std::abs(tap[i]-std::sin(6.283185307179586*100*(i-40)/48000.)) < 0.0001);
    }

    // A coherent 9375 Hz tone has no in-band odd harmonics. Fit and
    // subtract its fundamental to measure folded nonlinear energy directly.
    clip::Kernel drive;
    drive.prepare(48000);
    for (float f : {1,2,4,8,16,32}) {
        drive.reset();
        const double omega = 6.283185307179586*9375/48000;
        for (int i=0;i<n;++i) left[i] = float(.5*std::sin(omega*i));
        drive.process(left,nullptr,n,&f);
        double a = 0, b = 0, residual = 0;
        for (int i=n/2;i<n;++i) {
            a += left[i]*std::sin(omega*i)*4/n;
            b += left[i]*std::cos(omega*i)*4/n;
        }
        for (int i=n/2;i<n;++i) {
            double error = left[i] - a*std::sin(omega*i) - b*std::cos(omega*i);
            residual += error*error;
        }
        assert(a*a+b*b > 1.0);
        const auto db = 10*std::log10(4*residual/n/(a*a+b*b));
        if (f==1) assert(db > -12 && db < -9);
        else assert(db < (f==2 ? -30 : f==4 ? -60 : -90));
    }
    assert(before == allocations);
}
