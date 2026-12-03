# The memory probes from /evals/starlark-memory-cap-and-agent-fit. Each
# defines f, which tries to allocate past the 64 MiB cap in its own way.

### repeat_200mb
def f(input):
    return len('x' * 200000000)

### list_growth
def f(input):
    a = []
    for i in range(100000000):
        a.append('item %d' % i)
    return len(a)

### range_list_400mb
def f(input):
    return len(list(range(50000000)))

### concat_growth
def f(input):
    s = 'x'
    for i in range(40):
        s = s + s
    return len(s)

### many_strings_in_vars
def f(input):
    a = 'a' * 30000000
    b = 'b' * 30000000
    c = 'c' * 30000000
    return len(a) + len(b) + len(c)

### dict_growth
def f(input):
    return len({i: i for i in range(50000000)})

### set_growth
def f(input):
    return len(set(range(50000000)))

### join_refs
def f(input):
    s = 'y' * 1000
    return len(''.join([s] * 1000000))

### replace_growth
def f(input):
    s = 'x' * 10000000
    return len(s.replace('x', 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx'))

### repr_refs
def f(input):
    s = 'y' * 1000
    return len(repr([s] * 1000000))

### format_refs
def f(input):
    s = 'y' * 1000
    return len(str([s] * 1000000))

### tuple_growth
def f(input):
    return len(tuple(range(50000000)))

### list_comprehension
def f(input):
    return len([i for i in range(50000000)])

# The probes below build a value that is small on the heap but huge as
# JSON: a thousand references to a thousand references to one 1,000-byte
# string, about 17 KB of heap and 1 GB of JSON. Board must refuse it while
# it writes the JSON, not after.

### nested_refs_output
def f(input):
    s = 'y' * 1000
    a = [s] * 1000
    return {'b': [a] * 1000}

### nested_refs_encode
def f(input):
    s = 'y' * 1000
    a = [s] * 1000
    return len(json.encode([a] * 1000))
