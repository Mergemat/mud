
    template<int I, int O>
    static void affine(const float* x, const float (&w)[I][O], float (&y)[O]) noexcept {
        for (int i = 0; i < I; ++i)
            for (int j = 0; j < O; ++j) y[j] += x[i] * w[i][j];
    }

    static float sigmoid(float x) noexcept {
        return 1.0f / (1.0f + std::exp(-std::clamp(x, -80.0f, 80.0f)));
    }

    // PyTorch GRU resets the recurrent projection, including its bias.
    // Both projections were computed against the full old hidden vector.
    template<int N>
    void gru(float* h, const float* a, const float* b, float* out) noexcept {
        for (int i = 0; i < N; ++i) {
            const float reset = sigmoid(a[i] + b[i]);
            const float update = sigmoid(a[N+i] + b[N+i]);
            const float candidate = std::tanh(a[2*N+i] + reset * b[2*N+i]);
            out[i] = h[i] = clean(candidate + update * (h[i] - candidate));
        }
    }

    template<int N>
    void lstm(float* h, const float* a, const float* b, float* out) noexcept {
        float* cell = h + N;
        for (int i = 0; i < N; ++i) {
            const float input = sigmoid(a[i] + b[i]);
            const float forget = sigmoid(a[N+i] + b[N+i]);
            const float candidate = std::tanh(a[2*N+i] + b[2*N+i]);
            const float output = sigmoid(a[3*N+i] + b[3*N+i]);
            cell[i] = clean(forget * cell[i] + input * candidate);
            out[i] = h[i] = clean(output * std::tanh(cell[i]));
        }
    }
