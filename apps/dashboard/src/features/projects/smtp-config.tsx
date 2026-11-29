import { CopyButton } from "@/components/copy-button"
import { Table, TableBody, TableCell, TableHead, TableRow } from "@/components/ui/table"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { ScrollArea, ScrollBar } from "@/components/ui/scroll-area"
import { smtpSnippets, type SmtpConnection } from "@/lib/smtp-snippets"

const PASSWORD_UNKNOWN = "It cannot be read. Rotate the credentials to get a new one."

export function ConnectionDetails({ connection }: { connection: SmtpConnection }) {
  const rows: { label: string; value: string; copy: boolean }[] = [
    { label: "Host", value: connection.host, copy: true },
    { label: "Port", value: String(connection.port), copy: true },
    { label: "Username", value: connection.username, copy: true },
    {
      label: "Password",
      value: connection.password ?? PASSWORD_UNKNOWN,
      copy: Boolean(connection.password),
    },
    { label: "Encryption", value: "None (loopback only)", copy: false },
    { label: "Authentication", value: "PLAIN or LOGIN", copy: false },
  ]
  return (
    <Table>
      <TableBody>
        {rows.map((row) => (
          <TableRow key={row.label}>
            <TableHead scope="row" className="w-32">
              {row.label}
            </TableHead>
            <TableCell className="font-mono break-all whitespace-normal">
              {row.value}
            </TableCell>
            <TableCell className="w-10 text-right">
              {row.copy && (
                <CopyButton value={row.value} label={`Copy ${row.label.toLowerCase()}`} />
              )}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

export function ConfigSnippets({ connection }: { connection: SmtpConnection }) {
  const snippets = smtpSnippets(connection)
  return (
    <Tabs defaultValue={snippets[0]?.id} className="min-w-0">
      <TabsList className="max-w-full flex-wrap group-data-horizontal/tabs:h-auto">
        {snippets.map((snippet) => (
          <TabsTrigger key={snippet.id} value={snippet.id}>
            {snippet.label}
          </TabsTrigger>
        ))}
      </TabsList>
      {snippets.map((snippet) => (
        <TabsContent key={snippet.id} value={snippet.id}>
          <figure className="overflow-hidden rounded-lg border bg-muted/40">
            <figcaption className="flex items-center justify-between border-b py-1 pr-1 pl-3 text-xs text-muted-foreground">
              {snippet.file}
              <CopyButton value={snippet.code} label="Copy configuration" />
            </figcaption>
            <ScrollArea>
              <pre className="p-3 font-mono text-xs/relaxed">
                <code>{snippet.code}</code>
              </pre>
              <ScrollBar orientation="horizontal" />
            </ScrollArea>
          </figure>
        </TabsContent>
      ))}
    </Tabs>
  )
}
