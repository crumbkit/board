load("words.star", "stripped")

def note(input):
    out, err = board.run(programs.echo_word, word = input["word"])
    if err != None:
        refuse("sample::note::failed", err["message"])
    printed = stripped(out["stdout"])
    board.put("/sample/notes/" + input["word"], {"$type": "sample/note/v1", "printed": printed})
    return {"exit": out["exit"], "printed": printed}
