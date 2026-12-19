A note that documents Markdown keeps its nested fences:

````md
```js
const answer = 42
```
````

A block that shows a four-backtick fence:

`````md
````
nested
````
`````

Tildes inside a block need no longer fence:

```md
~~~
tilde fenced
~~~
```

Backticks opening a line, shorter than a fence:

```sh
`pwd` prints the folder
``two`` stays as typed
    ``` indented past a fence
```

A lone fence line inside a toggle:

<details>
<summary>Fence example</summary>

````md
```
````

</details>
