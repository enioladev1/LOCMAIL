import { Bar, BarChart, CartesianGrid, XAxis, YAxis } from "recharts"

import {
  ChartContainer,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from "@/components/ui/chart"
import type { ActivityPoint } from "@/lib/api/types"

import { dailyActivity } from "./activity"

const config = {
  count: { label: "Emails", color: "var(--chart-1)" },
} satisfies ChartConfig

const tick = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" })

export default function ActivityChart({
  points,
  days,
}: {
  points: ActivityPoint[]
  days: number
}) {
  const data = dailyActivity(points, days)
  return (
    <ChartContainer config={config} className="aspect-auto h-52 w-full">
      <BarChart accessibilityLayer data={data}>
        <CartesianGrid vertical={false} />
        <XAxis
          dataKey="day"
          tickLine={false}
          axisLine={false}
          tickMargin={8}
          minTickGap={24}
          tickFormatter={(day: number) => tick.format(day)}
        />
        <YAxis width={32} tickLine={false} axisLine={false} allowDecimals={false} />
        <ChartTooltip
          content={
            <ChartTooltipContent
              labelFormatter={(_, payload) => {
                const day: unknown = payload[0]?.payload?.day
                return typeof day === "number" ? tick.format(day) : ""
              }}
            />
          }
        />
        <Bar dataKey="count" fill="var(--color-count)" radius={3} />
      </BarChart>
    </ChartContainer>
  )
}
