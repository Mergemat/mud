function Control({ x, label, param, color, precision }: { x: number; label: string; param: Param; color: string; precision: number }) {
    return <Group x={x} y={368}>
        <Dial width={78} height={78} bind={param} color={color} stroke="#34323c" strokeWidth={4} fill="#191921" />
        <Text x={102} y={8} width={140} height={20} fontSize={14} color="#b7b5c4">{label}</Text>
        <Value x={100} y={29} width={140} height={40} fontSize={29} decimals={precision} bind={param} />
    </Group>
}

export default function View() {
    return <Panel width={840} height={480} background="#101016">
        <Shader src="Crystal.wgsl" width={840} height={332} fill="#101122" />
        <Text x={36} y={23} width={200} height={56} fontSize={44} weight={700}>Prism</Text>
        <Text x={39} y={81} width={170} height={24} fontSize={15} color="#bdbbd1">Stereo delay</Text>
        <Text x={628} y={32} width={176} height={22} fontSize={14} align="right" color="#bdbbd1">Output RMS</Text>
        <Readout x={628} y={55} width={176} height={36} fontSize={25} align="right" decimals={1} source={analysis.level} />
        <Spectrum x={0} y={250} width={840} height={82} source={analysis.response} minDb={-90} maxDb={0}
            color="#cabfff80" strokeWidth={1.2} fill="#a69bff17" />
        <Box y={332} width={840} height={1} fill="#35323f" />
        <Box x={280} y={373} width={1} height={68} fill="#302f39" />
        <Box x={560} y={373} width={1} height={68} fill="#302f39" />
        <Control x={40} label="Time" param={params.time} color="#7feeda" precision={0} />
        <Control x={320} label="Feedback" param={params.feedback} color="#bea2ff" precision={2} />
        <Control x={600} label="Mix" param={params.mix} color="#ffa1be" precision={2} />
    </Panel>;
}
