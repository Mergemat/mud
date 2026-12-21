plugin Stems "Stmz" {
    process {
        stem second = sidechain(2);
        stem first = sidechain;
        output = input + otherSidechain(2);
    }
}
