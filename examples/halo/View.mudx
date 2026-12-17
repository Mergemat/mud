function Knob({ x, label, param }: { x: number; label: string; param: Param }) {
    return <Group x={x} y={316}>
        <Dial y={2} width={68} height={68} bind={param} color="#e2ecff" stroke="#393645" />
        <Text x={84} y={8} width={114} height={22} fontSize={15} color="#aca7c3">{label}</Text>
        <Value x={84} y={28} width={114} height={34} fontSize={23} decimals={2} bind={param} />
    </Group>
}

export default function View() {
    return <Panel width={760} height={416} background="#100e19">
        <Shader src="Glow.metal" fill="#261c37" width={760} height={284} />
        <Text x={36} y={24} width={158} height={58} fontSize={52} weight={700}>Halo</Text>
        <Text x={38} y={85} width={162} height={22} color="#d8c9f6">Soft saturation</Text>
        <Text x={38} y={216} width={152} height={18} fontSize={14} color="#d8c9f6">Peak softening • L</Text>
        <Readout x={38} y={234} width={170} height={30} decimals={4} fontSize={21} source={analysis.reduction} />
        <Action action="undo" x={596} y={28} width={64} height={36}>
            <Text width={64} height={36} align="center">Undo</Text>
        </Action>
        <Action action="redo" x={666} y={28} width={64} height={36}>
            <Text width={64} height={36} align="center">Redo</Text>
        </Action>
        <Knob x={42} label="Drive" param={params.drive} />
        <Knob x={284} label="Mix" param={params.mix} />
        <Knob x={524} label="Quality" param={params.quality} />
    </Panel>
}
