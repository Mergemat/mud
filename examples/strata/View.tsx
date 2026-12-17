function Metric({ x, label, data, digits }: { x: number; label: string; data: Analysis; digits: number }) {
    return <Group x={x} y={16}>
        <Text width={130} height={16} color="#a9adb9" fontSize={13}>{label}</Text>
        <Readout y={17} width={176} height={32} source={data} decimals={digits} fontSize={24} />
    </Group>
}

export default function View() {
    return <Panel width={900} height={540} background="#0c0b14">
        <Text x={28} y={14} width={220} height={54} fontSize={36} weight={700}>Strata</Text>
        <Metric x={356} label="Peak frequency" data={analysis.tone} digits={1} />
        <Metric x={556} label="RMS" data={analysis.level} digits={2} />
        <Metric x={738} label="Correlation" data={analysis.phase} digits={3} />
        <Spectrogram x={28} y={82} width={844} height={246} source={analysis.history}
            fill="#0b0b21" endColor="#b14283" color="#ffde76" minDb={-108} />
        <Box x={28} y={338} width={844} height={152} fill="#171822"/>
        <Path x={28} y={338} width={844} height={152} stroke="#343442"
            d="M 0 38 L 844 38 M 0 76 L 844 76 M 0 114 L 844 114 M 281 0 L 281 152 M 563 0 L 563 152" />
        <Spectrum x={28} y={338} width={844} height={152} source={analysis.curve}
            color="#ffd379" strokeWidth={1.6} fill="#f89b4233" minDb={-96} />
        <Text x={28} y={494} width={90} height={28} color="#a9adb9">20 Hz</Text>
        <Text x={269} y={494} width={80} height={28} align="center" color="#a9adb9">200 Hz</Text>
        <Text x={551} y={494} width={80} height={28} align="center" color="#a9adb9">2 kHz</Text>
        <Text x={782} y={494} width={90} height={28} align="right" color="#a9adb9">20 kHz</Text>
    </Panel>
}
