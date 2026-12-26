export function routeUrl(value: Object | undefined): string | undefined {
  if (typeof value !== 'string') {
    return undefined;
  }
  switch (value) {
    case 'attention': return 'tern-internal://attention';
    case 'inbox': return 'tern-internal://inbox';
    case 'terminal': return 'tern-internal://terminal';
    case 'agent': return 'tern-internal://agent';
    case 'scan': return 'tern-internal://scan';
    default: return undefined;
  }
}
