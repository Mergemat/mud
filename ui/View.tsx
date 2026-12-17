export default function View() {
    return <Panel width={420} height={260} background="#18181b">
        <Text x={24} y={16} width={372} height={36} fontSize={20}>Amount</Text>
        <Dial x={24} y={76} width={108} height={108} bind={params.amount}
              stroke="#434345" color="#f9e485" strokeWidth={4} />
        <Value x={24} y={192} width={108} height={28} bind={params.amount}
               align="center" decimals={2} />
        <Spectrum x={164} y={76} width={230} height={108} source="input" color="#85858b" />
        <Spectrum x={164} y={76} width={230} height={108} source="output" color="#f9e485" />
    </Panel>
}
