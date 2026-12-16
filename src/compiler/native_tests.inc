#include <cstdio>
#include <cstdlib>
#include <new>
#include <limits>

static unsigned allocations = 0;
void* operator new(std::size_t n) {
    ++allocations;
    if (auto p = std::malloc(n ? n : 1)) return p;
    throw std::bad_alloc{};
}
void operator delete(void* p) noexcept { std::free(p); }
void* operator new[](std::size_t n) { return ::operator new(n); }
void operator delete[](void* p) noexcept { ::operator delete(p); }

#define CHECK(x) do { if (!(x)) { std::fprintf(stderr, "line %d: %s\n", __LINE__, #x); std::abort(); } } while(false)
static bool near(float a, float b) { return std::fabs(a-b)<0.00001f; }

int main() {
    constexpr auto infinity = std::numeric_limits<float>::infinity();
    {
        crossfeed::Kernel k;
        k.prepare(48000);
        float l[]={1,2}, r[]={3,4}, t[2]={}, v[2]={};
        k.process(l,r,2,nullptr,t,v,0);
        CHECK(l[0]==3 && l[1]==4 && r[0]==1 && r[1]==2);
        CHECK(t[0]==3 && v[1]==2);
        k.process(l,nullptr,2,nullptr);
        CHECK(l[0]==3 && l[1]==4);
    }
    {
        delay::Kernel k;
        k.prepare(1000);
        for (auto d : {-90.f, 0.f, 1.f, 1.25f, 2.5f, 4.f, 9.f}) {
            k.reset();
            float l[20]={1}, r[20]={-1}, tap[20]={};
            k.process(l,r,20,&d,tap,nullptr,0);
            const float age = std::clamp(d,1.f,4.f);
            for (int i=0;i<20;++i) {
                const float expected=std::max(0.f, 1.f - std::fabs(float(i)-age));
                CHECK(near(l[i],expected) && near(r[i],-expected));
                CHECK(near(tap[i],expected));
            }
        }
        // A post-write read sees the current sample at the one-frame tap.
        k.reset();
        float probe[6]={1,2,3,4,5,6}, advanced[6]={}, age=1;
        k.process(probe,nullptr,6,&age,advanced,nullptr,1);
        for (int i=0;i<6;i++) {
            CHECK(probe[i]==i);
            CHECK(advanced[i]==i+1);
        }
        k.prepare(48000);
        float mono[96]={1};
        float d=1;
        k.process(mono,nullptr,96,&d);
        CHECK(near(mono[48],1));
        CHECK(k.faults==0);
    }
    {
        // Compare the wrapped ring to an unbounded history, without clearing
        // the ring between runs. Exercise a sub-sample capacity, a fractional
        // capacity, the exact oldest tap, startup, and many complete wraps.
        delay::Kernel k;
        constexpr int n = 1024;
        float dry[n], l[n], r[n], t[n];
        for (int rate : {125, 250, 375, 1000, 44100}) {
            k.prepare(rate);
            for (float lag : {4.0f, .5f, 1.0f, 1.25f, 2.0f, 2.75f, 4.0f, 0.0f}) {
                k.reset();
                k.reset();
                const double age = std::clamp(lag * (double(rate) * .001), 1., std::max(1., rate * .004));
                const int steps = int(age);
                const float mix = float(age - steps);
                auto reference = [&](int i) {
                    const auto a = i >= steps ? dry[i-steps] : 0.f;
                    const auto b = i > steps ? dry[i-steps-1] : 0.f;
                    return a + (b-a)*mix;
                };
                for (int i=0; i<n; ++i) {
                    dry[i] = l[i] = 0.5f + 0.25f*std::sin(float(i));
                    r[i] = -l[i];
                }
                for (int j=0; j<n; j+=17)
                    k.process(l+j,r+j,std::min(17,n-j),&lag,t+j,nullptr,1);
                for (int i=0; i<n; ++i) {
                    CHECK(near(l[i], reference(i)) && near(r[i], -reference(i)));
                    CHECK(near(t[i], reference(i+1)));
                }
            }
        }
    }
    {
        ramp::Kernel k;
        k.prepare(1000);
        float p=.5f, a[]={1,1,1,1,1}, b[]={-1,-1,-1,-1,-1}, t[5]={};
        k.process(a,b,1,&p,t,nullptr,0);
        p=1.f;
        k.process(a+1,b+1,2,&p,t+1,nullptr,0);
        k.process(a+3,b+3,2,&p,t+3,nullptr,0);
        for(int i=0;i<5;i++) {
            CHECK(a[i]==.5f+.125f*i && b[i]==-a[i]);
            CHECK(t[i]==(i==0 ? 0 : a[i-1]));
        }
        k.reset(); p=5; a[0]=1;
        k.process(a,nullptr,1,&p,t,nullptr,1);
        CHECK(t[0]==1 && a[0]==1);
        k.reset(); a[0]=1;
        k.process(a,nullptr,1,&infinity);
        CHECK(a[0]==.25f && k.faults==1);
    }
    {
        phase::Kernel k;
        k.prepare(1000);
        float x[9]={}, y[9]={}, reverse[9]={};
        k.process(x,y,9,nullptr,reverse,nullptr,0);
        for(int i=0;i<9;i++) {
            CHECK(x[i]==(i%4)*.25f && y[i]==x[i]);
            CHECK(reverse[i]==((8-(i%8))%8)*.125f);
        }
        k.reset();
        k.process(x,nullptr,1,nullptr);
        CHECK(x[0]==0);
    }
    {
        numbers::Kernel k;
        k.prepare(48000);
        float x[]={1},y[]={1},t[1]={};
        k.process(x,y,1,nullptr,t,nullptr,0);
        CHECK(near(x[0],.5011872f) && near(y[0],1.5011872f));
        CHECK(near(t[0],16 + 3 + 2.75f + 3));
    }
    {
        fault::Kernel k;
        k.prepare(48000);
        float x[]={0,-1,1};
        k.process(x,nullptr,3,nullptr);
        CHECK(x[0]==0 && x[1]==0 && x[2]==2 && k.faults==2);
        k.reset();
        CHECK(k.faults==0);
    }
    {
        delayfault::Kernel k;
        k.prepare(44100);
        float x[]={0,1,0,infinity};
        k.process(x,nullptr,4,nullptr);
        CHECK(k.faults==5);
        for (auto v:x) CHECK(std::isfinite(v));
    }
    {
        bypass::Kernel k;
        k.prepare(48000);
        float x[]={1,-1,infinity,-infinity,std::numeric_limits<float>::quiet_NaN(),std::numeric_limits<float>::denorm_min()};
        k.process(x,nullptr,6,nullptr);
        CHECK(k.faults==3);
        for (int i=2;i<6;++i) CHECK(x[i]==0);
    }
    for (int rate:{44100,48000,96000,192000}) {
        glide::Kernel k;
        k.prepare(rate);
        float x[2048]={}, y[2048]={}, t[2048]={}, u[2048]={};
        const auto before=allocations;
        for (int n:{1,7,33,64,128,257,512,1024,2048}) {
            float p[]={1.25f,.3f,.75f};
            x[0]=.6f; y[0]=-.6f;
            for (int i=0;i<100;++i) {
                p[0]=i*3.3f;
                k.process(x,y,n,p,t,u,0);
                for(int j=0;j<n;++j) {CHECK(near(x[j],-y[j])); CHECK(near(t[j],-u[j]));}
            }
            k.reset();
        }
        CHECK(allocations==before);
    }
    return 0;
}
